// Intercepts web Notification() calls (forwards title + body + exact URL to KageNeko)
// and streams smooth ~15 FPS mini frames + exact currentTime from YouTube / YT Music!
(() => {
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
    const canvas = document.createElement("canvas");
    canvas.width = 96;
    canvas.height = 54;
    const ctx = canvas.getContext("2d", { alpha: false });
    let lastMetaAt = 0;

    setInterval(() => {
      const v = document.querySelector("video");
      if (!v || v.paused || v.readyState < 2) return;
      const now = Date.now();
      try {
        if (now - lastMetaAt >= 250) {
          lastMetaAt = now;
          chrome.runtime.sendMessage({
            type: "kage_video",
            url: location.href,
            title: document.title.replace(/ - YouTube( Music)?$/, ""),
            timestamp: v.currentTime || 0
          });
        }
        if (ctx) {
          ctx.drawImage(v, 0, 0, canvas.width, canvas.height);
          const png_b64 = canvas.toDataURL("image/png");
          chrome.runtime.sendMessage({ type: "kage_video_frame", png_b64 });
        }
      } catch (_) {}
    }, 66);
  }
})();
