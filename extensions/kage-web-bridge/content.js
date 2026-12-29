// Intercepts web Notification() calls (forwards title + body + exact URL to KageNeko)
// and streams crisp 192x108 raw RGBA frames at up to 60 FPS + exact currentTime from YouTube / YT Music!
(() => {
  const KAGE_URL = "http://127.0.0.1:47821";
  const OrigNotif = window.Notification;
  if (OrigNotif) {
    const Wrapped = function (title, options = {}) {
      try {
        chrome.runtime.sendMessage({
          type: "kage_notify",
          title: String(title || ""),
          body: String(options.body || ""),
          url: window.location.href
        });
      } catch (_) {}
      return new OrigNotif(title, options);
    };
    Wrapped.permission = OrigNotif.permission;
    Wrapped.requestPermission = OrigNotif.requestPermission.bind(OrigNotif);
    Wrapped.prototype = OrigNotif.prototype;
    window.Notification = Wrapped;
  }

  if (location.hostname.includes("youtube.com")) {
    const W = 192;
    const H = 108;
    const canvas = document.createElement("canvas");
    canvas.width = W;
    canvas.height = H;
    const ctx = canvas.getContext("2d", { alpha: false, willReadFrequently: true });
    let frameInFlight = false;
    let lastMetaAt = 0;

    function sendMeta(v) {
      const now = performance.now();
      if (now - lastMetaAt < 180) return;
      lastMetaAt = now;
      fetch(`${KAGE_URL}/video`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          url: location.href,
          title: document.title.replace(/ - YouTube( Music)?$/, ""),
          timestamp: v.currentTime || 0
        })
      }).catch(() => {});
    }

    function sendRawFrame(v) {
      if (!ctx || frameInFlight) return;
      frameInFlight = true;
      try {
        ctx.drawImage(v, 0, 0, W, H);
        const raw = ctx.getImageData(0, 0, W, H).data;
        fetch(`${KAGE_URL}/video_frame_raw?w=${W}&h=${H}`, {
          method: "POST",
          headers: { "Content-Type": "application/octet-stream" },
          body: raw
        })
          .catch(() => {})
          .finally(() => {
            frameInFlight = false;
          });
      } catch (_) {
        frameInFlight = false;
      }
    }

    function loop() {
      const v = document.querySelector("video");
      if (v && !v.paused && v.readyState >= 2) {
        sendMeta(v);
        sendRawFrame(v);
      }
      requestAnimationFrame(loop);
    }
    requestAnimationFrame(loop);
  }
})();
