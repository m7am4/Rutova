//! Web sites to get wallpapers from.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallpaperSource {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub url: &'static str,
}

pub struct WallpaperSources;

impl WallpaperSources {
    #[allow(non_upper_case_globals)]
    pub const all: [WallpaperSource; 2] = [
        WallpaperSource {
            name: "WallpaperWaves",
            subtitle: "wallpaperwaves.com",
            url: "https://wallpaperwaves.com/",
        },
        WallpaperSource {
            name: "MotionBGs",
            subtitle: "motionbgs.com",
            url: "https://motionbgs.com/",
        },
    ];
}

#[cfg(test)]
mod tests {
    #[test]
    fn wallpaper_download_sources_are_exact_and_safe() {
        use super::WallpaperSources;
        assert_eq!(WallpaperSources::all.len(), 2);
        assert_eq!(
            WallpaperSources::all[0].url,
            "https://wallpaperwaves.com/"
        );
        assert_eq!(WallpaperSources::all[1].url, "https://motionbgs.com/");
        for src in WallpaperSources::all {
            assert!(rutova_core::build::safe_link(src.url), "{}", src.url);
        }
        assert_ne!(WallpaperSources::all[0].url, WallpaperSources::all[1].url);
    }
}
