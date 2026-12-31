//! The embedded phone client files (`src/assets/**`), served by `http.rs` without auth.

/// One embedded file served without auth. A fixed table: no path traversal is possible.
pub(super) struct Asset {
    pub(super) name: &'static str,
    pub(super) content_type: &'static str,
    pub(super) body: &'static [u8],
}

/// The phone client (stream C owns `src/assets/**`; this crate only embeds it).
const ASSETS: &[Asset] = &[
    Asset {
        name: "index.html",
        content_type: "text/html; charset=utf-8",
        body: include_bytes!("../assets/index.html"),
    },
    Asset {
        name: "drawer.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/drawer.js"),
    },
    Asset {
        name: "drawer.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/drawer.css"),
    },
    Asset {
        name: "app.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/app.js"),
    },
    Asset {
        name: "style.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/style.css"),
    },
    Asset {
        name: "pair.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/pair.css"),
    },
    Asset {
        name: "sessions.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/sessions.css"),
    },
    Asset {
        name: "chat.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/chat.css"),
    },
    Asset {
        name: "settings.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/settings.css"),
    },
    Asset {
        name: "glass.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/glass.css"),
    },
    Asset {
        name: "refresh.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/refresh.css"),
    },
    Asset {
        name: "avatar.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/avatar.js"),
    },
    Asset {
        name: "liquid.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/liquid.css"),
    },
    Asset {
        name: "liquid_chrome.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/liquid_chrome.css"),
    },
    Asset {
        name: "motion.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/motion.css"),
    },
    Asset {
        name: "motion.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/motion.js"),
    },
    Asset {
        name: "widgets.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/widgets.js"),
    },
    Asset {
        name: "newchat.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/newchat.css"),
    },
    Asset {
        name: "newchat.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/newchat.js"),
    },
    Asset {
        name: "theme.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/theme.css"),
    },
    Asset {
        name: "theme.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/theme.js"),
    },
    Asset {
        name: "appearance.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/appearance.js"),
    },
    Asset {
        name: "picker.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/picker.css"),
    },
    Asset {
        name: "picker.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/picker.js"),
    },
    Asset {
        name: "pulls.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/pulls.css"),
    },
    Asset {
        name: "pulls.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/pulls.js"),
    },
    Asset {
        name: "settings_edit.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/settings_edit.css"),
    },
    Asset {
        name: "settings_edit.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/settings_edit.js"),
    },
    Asset {
        name: "usage.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/usage.css"),
    },
    Asset {
        name: "usage.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/usage.js"),
    },
    Asset {
        name: "usage_charts.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/usage_charts.js"),
    },
    Asset {
        name: "sessions.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/sessions.js"),
    },
    Asset {
        name: "settings.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/settings.js"),
    },
    Asset {
        name: "relay.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/relay.js"),
    },
    Asset {
        name: "media.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/media.js"),
    },
    Asset {
        name: "media_files.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/media_files.js"),
    },
    Asset {
        name: "thinking.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/thinking.js"),
    },
    Asset {
        name: "newchat_sheet.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/newchat_sheet.js"),
    },
    Asset {
        name: "docview.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/docview.js"),
    },
    Asset {
        name: "docview.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/docview.css"),
    },
    Asset {
        name: "wallpaper.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/wallpaper.js"),
    },
    Asset {
        name: "wallpaper.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/wallpaper.css"),
    },
    Asset {
        name: "media.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/media.css"),
    },
    Asset {
        name: "subagents.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/subagents.js"),
    },
    Asset {
        name: "subagents.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/subagents.css"),
    },
    Asset {
        name: "orchestra.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/orchestra.js"),
    },
    Asset {
        name: "orchestra_sheet.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/orchestra_sheet.js"),
    },
    Asset {
        name: "orchestra_diagram.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/orchestra_diagram.js"),
    },
    Asset {
        name: "orchestra_routing.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/orchestra_routing.js"),
    },
    Asset {
        name: "orchestra.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/orchestra.css"),
    },
    Asset {
        name: "orchestra_sub.css",
        content_type: "text/css; charset=utf-8",
        body: include_bytes!("../assets/orchestra_sub.css"),
    },
    Asset {
        name: "manifest.webmanifest",
        content_type: "application/manifest+json",
        body: include_bytes!("../assets/manifest.webmanifest"),
    },
    Asset {
        name: "sw.js",
        content_type: "text/javascript; charset=utf-8",
        body: include_bytes!("../assets/sw.js"),
    },
    Asset {
        name: "geist-400.woff2",
        content_type: "font/woff2",
        body: include_bytes!("../assets/geist-400.woff2"),
    },
    Asset {
        name: "geist-500.woff2",
        content_type: "font/woff2",
        body: include_bytes!("../assets/geist-500.woff2"),
    },
    Asset {
        name: "geist-600.woff2",
        content_type: "font/woff2",
        body: include_bytes!("../assets/geist-600.woff2"),
    },
    Asset {
        name: "geist-mono-400.woff2",
        content_type: "font/woff2",
        body: include_bytes!("../assets/geist-mono-400.woff2"),
    },
    Asset {
        name: "glass_reeded.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_reeded.jpg"),
    },
    Asset {
        name: "glass_frosted.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_frosted.jpg"),
    },
    Asset {
        name: "glass_hammered.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_hammered.jpg"),
    },
    Asset {
        name: "glass_block.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_block.jpg"),
    },
    Asset {
        name: "glass_prism.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_prism.jpg"),
    },
    Asset {
        name: "glass_fishscale.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_fishscale.jpg"),
    },
    Asset {
        name: "glass_bullseye.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_bullseye.jpg"),
    },
    Asset {
        name: "glass_wave.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_wave.jpg"),
    },
    Asset {
        name: "glass_rain.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_rain.jpg"),
    },
    Asset {
        name: "glass_crackle.jpg",
        content_type: "image/jpeg",
        body: include_bytes!("../assets/glass_crackle.jpg"),
    },
    Asset {
        name: "glass_fade.png",
        content_type: "image/png",
        body: include_bytes!("../assets/glass_fade.png"),
    },
    Asset {
        name: "icon.svg",
        content_type: "image/svg+xml",
        body: include_bytes!("../assets/icon.svg"),
    },
];

pub(super) fn asset(name: &str) -> Option<&'static Asset> {
    ASSETS.iter().find(|asset| asset.name == name)
}
