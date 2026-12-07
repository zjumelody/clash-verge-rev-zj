//! ZJ 定制：按 macOS 活动监视器的方式解析进程/应用图标，供 ZJ连接侧栏「按客户端」显示。
//! 非 macOS 平台返回空结果，前端回退到内置终端/程序图标。

use std::collections::HashMap;

use crate::cmd::{CmdResult, StringifyErr as _};

/// 批量获取侧栏客户端条目对应的图标（`data:image/png;base64,...`）。
///
/// 接受 ZJ 侧栏的 facet key：
/// - `app-bundle:<.app 路径>`
/// - `process-path:<可执行文件路径>`
/// - `process-name:<进程名>`
pub async fn resolve_process_icons(keys: Vec<String>) -> CmdResult<HashMap<String, Option<String>>> {
    #[cfg(target_os = "macos")]
    {
        tokio::task::spawn_blocking(move || macos::resolve_icons(&keys))
            .await
            .stringify_err()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = keys;
        Ok(HashMap::new())
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::LazyLock;

    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use objc2::rc::{Retained, autoreleasepool};
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
    use parking_lot::Mutex;

    /// 64×64 像素可覆盖 20-22pt 图标在 1x / 2x / 3x 屏幕下的清晰显示，单张 PNG 仅数 KB。
    const ICON_SIZE_PX: isize = 64;
    const ICON_SIZE_PT: f64 = 64.0;
    /// 限制内存缓存上限，避免长时间运行累积过多临时路径。
    const MAX_CACHE_ENTRIES: usize = 512;

    const NS_BITMAP_IMAGE_FILE_TYPE_PNG: usize = 4;
    const NS_COMPOSITING_OPERATION_SOURCE_OVER: usize = 2;
    const NS_IMAGE_INTERPOLATION_HIGH: usize = 3;

    static PATH_ICON_CACHE: LazyLock<Mutex<HashMap<PathBuf, Option<String>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    static KEY_ICON_CACHE: LazyLock<Mutex<HashMap<String, Option<String>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    static GENERIC_EXEC_ICON: LazyLock<Option<String>> = LazyLock::new(|| render_file_icon(Path::new("/bin/sh")));

    enum IconTarget {
        File(PathBuf),
        GenericExec,
    }

    pub fn resolve_icons(keys: &[String]) -> HashMap<String, Option<String>> {
        let mut result = HashMap::with_capacity(keys.len());
        for key in keys {
            if let Some(cached) = KEY_ICON_CACHE.lock().get(key).cloned() {
                result.insert(key.clone(), cached);
                continue;
            }
            let icon = resolve_single_key(key);
            let mut cache = KEY_ICON_CACHE.lock();
            if cache.len() >= MAX_CACHE_ENTRIES {
                cache.clear();
            }
            cache.insert(key.clone(), icon.clone());
            drop(cache);
            result.insert(key.clone(), icon);
        }
        result
    }

    fn resolve_single_key(key: &str) -> Option<String> {
        let target = resolve_icon_target(key)?;
        match target {
            IconTarget::File(path) => cached_file_icon(&path).or_else(|| GENERIC_EXEC_ICON.clone()),
            IconTarget::GenericExec => GENERIC_EXEC_ICON.clone(),
        }
    }

    fn cached_file_icon(path: &Path) -> Option<String> {
        if let Some(cached) = PATH_ICON_CACHE.lock().get(path).cloned() {
            return cached;
        }
        let rendered = render_file_icon(path);
        let mut cache = PATH_ICON_CACHE.lock();
        if cache.len() >= MAX_CACHE_ENTRIES {
            cache.clear();
        }
        cache.insert(path.to_path_buf(), rendered.clone());
        drop(cache);
        rendered
    }

    fn canonicalize_or_keep(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    fn has_bundle_suffix(path: &Path, suffix: &str) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.len() > suffix.len() && name.to_ascii_lowercase().ends_with(suffix))
    }

    /// 查找路径所属的最佳 `.app` 包：
    /// 若存在嵌套 `.app`（如 Helper.app、Xcode/Simulator.app），内层有自带图标时优先内层，
    /// 否则回退到最外层宿主 `.app`，避免显示空白通用应用图标。
    fn find_best_app_bundle(path: &Path) -> Option<PathBuf> {
        let bundles: Vec<&Path> = path
            .ancestors()
            .filter(|p| has_bundle_suffix(p, ".app") && p.is_dir())
            .collect();
        let outer = *bundles.last()?;
        if bundles.len() > 1 {
            for inner in &bundles[..bundles.len() - 1] {
                if bundle_has_custom_icon(inner) {
                    return Some(canonicalize_or_keep(inner));
                }
            }
        }
        Some(canonicalize_or_keep(outer))
    }

    /// 独立 `.appex` / `.prefPane`（不在 `.app` 内）若自带图标，则使用其包图标。
    fn find_standalone_plugin_bundle(path: &Path) -> Option<PathBuf> {
        for ancestor in path.ancestors() {
            if (has_bundle_suffix(ancestor, ".appex") || has_bundle_suffix(ancestor, ".prefpane"))
                && ancestor.is_dir()
                && bundle_has_custom_icon(ancestor)
            {
                return Some(canonicalize_or_keep(ancestor));
            }
        }
        None
    }

    fn find_app_by_name(name: &str) -> Option<PathBuf> {
        let trimmed = name.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
        {
            return None;
        }
        let bundle_name = if trimmed.to_ascii_lowercase().ends_with(".app") {
            trimmed.to_owned()
        } else {
            format!("{trimmed}.app")
        };
        let mut dirs_to_check: Vec<PathBuf> = vec![
            PathBuf::from("/Applications"),
            PathBuf::from("/Applications/Utilities"),
            PathBuf::from("/System/Applications"),
            PathBuf::from("/System/Applications/Utilities"),
            PathBuf::from("/System/Library/CoreServices"),
        ];
        if let Some(home) = dirs::home_dir() {
            dirs_to_check.push(home.join("Applications"));
        }
        for dir in dirs_to_check {
            let candidate = dir.join(&bundle_name);
            if candidate.is_dir() {
                return Some(canonicalize_or_keep(&candidate));
            }
        }
        None
    }

    fn resolve_icon_target(key: &str) -> Option<IconTarget> {
        if let Some(bundle) = key.strip_prefix("app-bundle:") {
            let trimmed = bundle.trim();
            if trimmed.is_empty() {
                return Some(IconTarget::GenericExec);
            }
            let path = Path::new(trimmed);
            return Some(if path.exists() {
                IconTarget::File(canonicalize_or_keep(path))
            } else {
                IconTarget::GenericExec
            });
        }
        if let Some(raw_path) = key.strip_prefix("process-path:") {
            let trimmed = raw_path.trim();
            if trimmed.is_empty() {
                return Some(IconTarget::GenericExec);
            }
            let orig = Path::new(trimmed);
            let canonical = std::fs::canonicalize(orig).ok();
            if let Some(bundle) = find_best_app_bundle(orig)
                .or_else(|| canonical.as_deref().and_then(find_best_app_bundle))
                .or_else(|| find_standalone_plugin_bundle(orig))
                .or_else(|| canonical.as_deref().and_then(find_standalone_plugin_bundle))
            {
                return Some(IconTarget::File(bundle));
            }
            if let Some(resolved) = canonical
                && resolved.exists()
            {
                return Some(IconTarget::File(resolved));
            }
            return Some(if orig.exists() {
                IconTarget::File(orig.to_path_buf())
            } else {
                IconTarget::GenericExec
            });
        }
        if let Some(name) = key.strip_prefix("process-name:") {
            return Some(match find_app_by_name(name) {
                Some(app) => IconTarget::File(app),
                None => IconTarget::GenericExec,
            });
        }
        None
    }

    fn bundle_has_custom_icon(bundle_path: &Path) -> bool {
        autoreleasepool(|_| {
            let Some(path_str) = bundle_path.to_str() else {
                return false;
            };
            let ns_path = NSString::from_str(path_str);
            let bundle: *mut AnyObject = unsafe { msg_send![class!(NSBundle), bundleWithPath: &*ns_path] };
            if bundle.is_null() {
                return false;
            }
            for key in ["CFBundleIconName", "CFBundleIcons"] {
                let ns_key = NSString::from_str(key);
                let val: *mut AnyObject = unsafe { msg_send![bundle, objectForInfoDictionaryKey: &*ns_key] };
                if is_non_empty_plist_value(val) {
                    return true;
                }
            }
            let icon_file_key = NSString::from_str("CFBundleIconFile");
            let val: *mut AnyObject = unsafe { msg_send![bundle, objectForInfoDictionaryKey: &*icon_file_key] };
            if val.is_null() {
                return false;
            }
            let is_str: Bool = unsafe { msg_send![val, isKindOfClass: class!(NSString)] };
            if !is_str.as_bool() {
                return false;
            }
            let len: usize = unsafe { msg_send![val, length] };
            if len == 0 {
                return false;
            }
            let direct: *mut AnyObject =
                unsafe { msg_send![bundle, pathForResource: val, ofType: std::ptr::null::<AnyObject>()] };
            if !direct.is_null() {
                return true;
            }
            let icns = NSString::from_str("icns");
            let with_ext: *mut AnyObject = unsafe { msg_send![bundle, pathForResource: val, ofType: &*icns] };
            !with_ext.is_null()
        })
    }

    fn is_non_empty_plist_value(val: *mut AnyObject) -> bool {
        if val.is_null() {
            return false;
        }
        let is_str: Bool = unsafe { msg_send![val, isKindOfClass: class!(NSString)] };
        if is_str.as_bool() {
            let len: usize = unsafe { msg_send![val, length] };
            return len > 0;
        }
        let is_dict: Bool = unsafe { msg_send![val, isKindOfClass: class!(NSDictionary)] };
        if is_dict.as_bool() {
            let count: usize = unsafe { msg_send![val, count] };
            return count > 0;
        }
        true
    }

    fn render_file_icon(path: &Path) -> Option<String> {
        if !path.exists() {
            return None;
        }
        let png = render_file_icon_png(path)?;
        let encoded = BASE64_STANDARD.encode(png);
        Some(format!("data:image/png;base64,{encoded}"))
    }

    fn render_file_icon_png(path: &Path) -> Option<Vec<u8>> {
        autoreleasepool(|_| {
            let path_str = path.to_str()?;
            let ws: *mut AnyObject = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
            if ws.is_null() {
                return None;
            }
            let ns_path = NSString::from_str(path_str);
            let icon: *mut AnyObject = unsafe { msg_send![ws, iconForFile: &*ns_path] };
            if icon.is_null() {
                return None;
            }
            render_ns_image_to_png(icon)
        })
    }

    fn render_ns_image_to_png(icon: *mut AnyObject) -> Option<Vec<u8>> {
        let color_space = NSString::from_str("NSCalibratedRGBColorSpace");
        let rep_alloc: *mut AnyObject = unsafe { msg_send![class!(NSBitmapImageRep), alloc] };
        if rep_alloc.is_null() {
            return None;
        }
        let rep_raw: *mut AnyObject = unsafe {
            msg_send![
                rep_alloc,
                initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
                pixelsWide: ICON_SIZE_PX,
                pixelsHigh: ICON_SIZE_PX,
                bitsPerSample: 8isize,
                samplesPerPixel: 4isize,
                hasAlpha: Bool::YES,
                isPlanar: Bool::NO,
                colorSpaceName: &*color_space,
                bytesPerRow: 0isize,
                bitsPerPixel: 0isize
            ]
        };
        let rep = unsafe { Retained::from_raw(rep_raw) }?;
        let rep_size = NSSize::new(ICON_SIZE_PT, ICON_SIZE_PT);
        let _: () = unsafe { msg_send![&*rep, setSize: rep_size] };

        let ctx: *mut AnyObject =
            unsafe { msg_send![class!(NSGraphicsContext), graphicsContextWithBitmapImageRep: &*rep] };
        if ctx.is_null() {
            return None;
        }

        let _: () = unsafe { msg_send![class!(NSGraphicsContext), saveGraphicsState] };
        let _: () = unsafe { msg_send![class!(NSGraphicsContext), setCurrentContext: ctx] };
        let _: () = unsafe { msg_send![ctx, setImageInterpolation: NS_IMAGE_INTERPOLATION_HIGH] };

        let dst_rect = NSRect::new(NSPoint::new(0.0, 0.0), rep_size);
        let src_rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        let _: () = unsafe { msg_send![icon, setSize: rep_size] };
        let _: () = unsafe {
            msg_send![
                icon,
                drawInRect: dst_rect,
                fromRect: src_rect,
                operation: NS_COMPOSITING_OPERATION_SOURCE_OVER,
                fraction: 1.0f64
            ]
        };
        let _: () = unsafe { msg_send![ctx, flushGraphics] };
        let _: () = unsafe { msg_send![class!(NSGraphicsContext), restoreGraphicsState] };

        let props: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
        let png_data: *mut AnyObject =
            unsafe { msg_send![&*rep, representationUsingType: NS_BITMAP_IMAGE_FILE_TYPE_PNG, properties: &*props] };
        if png_data.is_null() {
            return None;
        }
        let len: usize = unsafe { msg_send![png_data, length] };
        if len == 0 {
            return None;
        }
        let ptr: *const u8 = unsafe { msg_send![png_data, bytes] };
        if ptr.is_null() {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        Some(bytes.to_vec())
    }

    #[cfg(test)]
    #[allow(
        clippy::expect_used,
        clippy::panic,
        clippy::unwrap_used,
        reason = "tests assert by panicking"
    )]
    mod tests {
        use super::{IconTarget, render_file_icon_png, render_ns_image_to_png, resolve_icon_target, resolve_icons};
        use objc2::rc::{Retained, autoreleasepool};
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        use objc2_foundation::NSString;
        use std::path::Path;

        #[test]
        fn renders_valid_64x64_png_from_icns_and_workspace() {
            let icns_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/icon.icns");
            let icns_png = autoreleasepool(|_| {
                let ns_path = NSString::from_str(icns_path.to_str().expect("utf8 path"));
                let alloc: *mut AnyObject = unsafe { msg_send![class!(NSImage), alloc] };
                let img_raw: *mut AnyObject = unsafe { msg_send![alloc, initWithContentsOfFile: &*ns_path] };
                let img = unsafe { Retained::from_raw(img_raw) }.expect("load icon.icns");
                render_ns_image_to_png(Retained::as_ptr(&img).cast_mut()).expect("render icon.icns to PNG")
            });
            assert!(icns_png.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(&icns_png[16..20], &64u32.to_be_bytes());
            assert_eq!(&icns_png[20..24], &64u32.to_be_bytes());
            assert!(
                icns_png.len() > 2500,
                "rendered app icon should contain rich image data, got {} bytes",
                icns_png.len()
            );

            let exec_png = render_file_icon_png(Path::new("/bin/sh")).expect("/bin/sh exec icon should render");
            assert!(exec_png.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(&exec_png[16..20], &64u32.to_be_bytes());
            assert_eq!(&exec_png[20..24], &64u32.to_be_bytes());
            assert_ne!(icns_png, exec_png);
        }

        #[test]
        fn resolves_app_binary_to_enclosing_bundle_and_unknown_to_generic_exec() {
            match resolve_icon_target("process-path:/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder") {
                Some(IconTarget::File(path)) => assert!(path.ends_with("Finder.app")),
                _ => panic!("expected Finder.app bundle target"),
            }
            assert!(matches!(
                resolve_icon_target("process-path:/nonexistent/path/to/bin"),
                Some(IconTarget::GenericExec)
            ));
            assert!(resolve_icon_target("source:192.168.1.1").is_none());

            let batch = resolve_icons(&[
                "app-bundle:/System/Applications/Calculator.app".to_owned(),
                "process-name:Finder".to_owned(),
                "process-name:nonexistent-daemon-xyz".to_owned(),
                "source:192.168.1.1".to_owned(),
            ]);
            assert!(
                batch
                    .get("app-bundle:/System/Applications/Calculator.app")
                    .and_then(Option::as_deref)
                    .is_some_and(|s| s.starts_with("data:image/png;base64,"))
            );
            assert!(
                batch
                    .get("process-name:Finder")
                    .and_then(Option::as_deref)
                    .is_some_and(|s| s.starts_with("data:image/png;base64,"))
            );
            assert!(
                batch
                    .get("process-name:nonexistent-daemon-xyz")
                    .and_then(Option::as_deref)
                    .is_some_and(|s| s.starts_with("data:image/png;base64,"))
            );
            assert_eq!(batch.get("source:192.168.1.1").and_then(Option::as_deref), None);
        }
    }
}
