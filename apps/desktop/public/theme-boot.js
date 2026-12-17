// Applies the persisted theme preference before first paint to prevent a
// light flash in dark mode. Keep the storage key and resolution in sync
// with src/app/app-theme.ts.
(function () {
  var stored = null;
  try {
    stored = window.localStorage.getItem("vrcs.theme");
  } catch (error) {
    stored = null;
  }
  var dark = stored === "dark"
    || (stored !== "light" && window.matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.setAttribute("data-theme", dark ? "dark" : "light");

  try {
    var fontRaw = window.localStorage.getItem("vrcs.customFont");
    if (fontRaw) {
      var fontPref = JSON.parse(fontRaw);
      if (fontPref && fontPref.mode === "system" && typeof fontPref.family === "string") {
        var family = fontPref.family.replace(/[\u0000-\u001f\u007f]/g, "").trim().slice(0, 128).trim();
        if (family) {
          var escaped = family.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
          document.documentElement.style.setProperty("--font-ui-custom", '"' + escaped + '"');
          document.documentElement.setAttribute("data-custom-font", "true");
        }
      }
    }
  } catch (error) {
    // Ignore unavailable or malformed font storage before React boots.
  }
})();
