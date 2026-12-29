use qi_core::LyricLine;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE,
};

static LYRICS_CACHE: OnceLock<Mutex<HashMap<String, Vec<LyricLine>>>> = OnceLock::new();

#[derive(Deserialize)]
struct LrcLibItem {
    #[serde(rename = "trackName", default)]
    track_name: String,
    #[serde(rename = "artistName", default)]
    artist_name: String,
    #[serde(default)]
    duration: f32,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Parses standard LRC `[mm:ss.xx] lyric text` into sorted `LyricLine`s.
pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('[') {
            continue;
        }
        let Some(end) = trimmed.find(']') else {
            continue;
        };
        let ts = &trimmed[1..end];
        let text = trimmed[end + 1..].trim();
        if text.is_empty() {
            continue;
        }
        let Some((min_s, sec_s)) = ts.split_once(':') else {
            continue;
        };
        if let (Ok(m), Ok(s)) = (min_s.parse::<f32>(), sec_s.parse::<f32>()) {
            out.push(LyricLine {
                time_secs: m * 60.0 + s,
                text: text.to_string(),
            });
        }
    }
    out.sort_by(|a, b| {
        a.time_secs
            .partial_cmp(&b.time_secs)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

fn winhttp_get_https(host: &str, path: &str) -> Option<String> {
    unsafe {
        let h_session = WinHttpOpen(
            w!("KageIsland/0.3 (https://github.com/quangdev)"),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }

        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), 443, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let h_request = WinHttpOpenRequest(
            h_connect,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_request.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let mut body = Vec::new();
        let ok = WinHttpSendRequest(h_request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_request, std::ptr::null_mut()).is_ok();

        if ok {
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(h_request, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let to_read = avail.min(16384) as usize;
                let mut chunk = vec![0u8; to_read];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    h_request,
                    chunk.as_mut_ptr() as *mut _,
                    to_read as u32,
                    &mut read,
                )
                .is_err()
                    || read == 0
                {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > 512 * 1024 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_request);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if body.is_empty() {
            None
        } else {
            String::from_utf8(body).ok()
        }
    }
}

fn clean_search_title(title: &str, artist: &str) -> String {
    let mut t = title.to_string();
    // Remove leading "ARTIST - " prefix duplicated by YouTube titles
    if !artist.is_empty() {
        let prefix = format!("{} - ", artist);
        if t.to_lowercase().starts_with(&prefix.to_lowercase()) {
            t = t[prefix.len()..].to_string();
        }
    }
    if let Some(pos) = t.find(" - ") {
        let after = t[pos + 3..].trim();
        if after.len() >= 4 {
            t = after.to_string();
        }
    }
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let (Some(i), Some(j)) = (t.find(open), t.find(close)) {
            if j > i {
                t.replace_range(i..=j, " ");
            } else {
                break;
            }
        }
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn score_candidate(item: &LrcLibItem, cleaned_title: &str, artist: &str, target_dur: f32) -> i32 {
    let mut score = 0i32;
    let tn = item.track_name.to_lowercase();
    let an = item.artist_name.to_lowercase();
    let qt = cleaned_title.to_lowercase();
    let qa = artist.to_lowercase();

    if !qt.is_empty() {
        if tn == qt {
            score += 60;
        } else if tn.contains(&qt) || qt.contains(&tn) {
            score += 35;
        }
    }
    if !qa.is_empty() && qa != "youtube" {
        if an.contains(&qa) || qa.contains(&an) {
            score += 40;
        }
    }
    // Strongly favor matching track duration so live/remix/radio edits don't drift or mismatch!
    if target_dur > 10.0 && item.duration > 10.0 {
        let diff = (item.duration - target_dur).abs();
        if diff <= 3.0 {
            score += 55;
        } else if diff <= 8.0 {
            score += 30;
        } else if diff <= 20.0 {
            score += 5;
        } else {
            score -= 40;
        }
    }
    score
}

fn search_lrclib(query: &str, cleaned_title: &str, artist: &str, target_dur: f32) -> Vec<LyricLine> {
    let path = format!("/api/search?q={}", url_encode(query));
    winhttp_get_https("lrclib.net", &path)
        .and_then(|json| serde_json::from_str::<Vec<LrcLibItem>>(&json).ok())
        .and_then(|items| {
            items
                .into_iter()
                .filter_map(|it| {
                    let lrc = it.synced_lyrics.as_deref()?.trim();
                    if lrc.is_empty() {
                        return None;
                    }
                    let sc = score_candidate(&it, cleaned_title, artist, target_dur);
                    Some((sc, lrc.to_string()))
                })
                .max_by_key(|(sc, _)| *sc)
                .filter(|(sc, _)| *sc >= 20)
                .map(|(_, lrc)| lrc)
        })
        .map(|lrc| parse_lrc(&lrc))
        .unwrap_or_default()
}

/// Fetches best-matching synced lyrics from LRCLIB (scored by title, artist & duration).
pub fn fetch_synced_lyrics(title: &str, artist: &str, target_dur: f32) -> Vec<LyricLine> {
    let cache_key = format!("{}|{}|{:.0}", title, artist, target_dur);
    let cache = LYRICS_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&cache_key) {
            return hit.clone();
        }
    }

    let cleaned = clean_search_title(title, artist);
    let query = if artist.is_empty() || artist.eq_ignore_ascii_case("YouTube") {
        cleaned.clone()
    } else {
        format!("{} {}", cleaned, artist)
    };

    let mut parsed = search_lrclib(&query, &cleaned, artist, target_dur);
    // Fallback: try cleaned title alone if artist+title returned nothing
    if parsed.is_empty() && !cleaned.is_empty() && cleaned != query {
        parsed = search_lrclib(&cleaned, &cleaned, artist, target_dur);
    }

    // Only cache non-empty results so transient network errors retry automatically!
    if !parsed.is_empty() {
        if let Ok(mut guard) = cache.lock() {
            if guard.len() > 64 {
                guard.clear();
            }
            guard.insert(cache_key, parsed.clone());
        }
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lrc_extracts_vietnamese_timestamps() {
        let sample = "[00:12.50] Đêm mưa Sài Gòn\n[00:16.20] Nhớ một người phương xa\n[ar:Test]";
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 2);
        assert!((lines[0].time_secs - 12.5).abs() < 0.01);
        assert_eq!(lines[0].text, "Đêm mưa Sài Gòn");
        assert_eq!(lines[1].text, "Nhớ một người phương xa");
    }
}
