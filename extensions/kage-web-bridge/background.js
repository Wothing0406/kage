const KAGE_URL = "http://127.0.0.1:47821";
let frameInFlight = false;

chrome.runtime.onMessage.addListener((msg, sender) => {
  if (!msg || !msg.type) return;
  if (msg.type === "kage_notify") {
    fetch(`${KAGE_URL}/notify`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        app: sender?.tab?.url ? new URL(sender.tab.url).hostname : "Web",
        title: msg.title || "Thông báo Web",
        body: msg.body || "",
        url: msg.url || sender?.tab?.url || ""
      })
    }).catch(() => {});
  } else if (msg.type === "kage_video") {
    fetch(`${KAGE_URL}/video`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        url: msg.url || sender?.tab?.url || "",
        title: msg.title || "YouTube Video",
        timestamp: Number(msg.timestamp || 0)
      })
    }).catch(() => {});
  } else if (msg.type === "kage_video_frame") {
    if (frameInFlight) return; // Prevent request pile-up / lag!
    frameInFlight = true;
    fetch(`${KAGE_URL}/video_frame`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ png_b64: msg.png_b64 || "" })
    })
      .catch(() => {})
      .finally(() => {
        frameInFlight = false;
      });
  }
});
