//! Acciones sobre los archivos de la bandeja (como DynaDrop o Droppy): comprimir en ZIP, convertir
//! imágenes a PNG o JPG y copiar el texto de una imagen con el OCR de Windows. Todo en un hilo aparte;
//! el resultado entra en la bandeja y la isla lo avisa.

use super::*;

/// Formatos de imagen que se pueden convertir o leer con OCR.
pub fn is_image(path: &str) -> bool {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "webp" | "heic" | "jxr" | "ico")
}

/// Ruta libre junto a `dir` con ese nombre: «x.png», «x (2).png», «x (3).png»…
pub fn unique(dir: &std::path::Path, stem: &str, ext: &str) -> std::path::PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() { p = dir.join(format!("{stem} ({n}).{ext}")); n += 1; }
    p
}

fn done(ok: bool, what: u8, out: Option<String>) {
    if let Some(o) = out.filter(|_| ok) { live::shelf_add(vec![o]); }
    live::show(live::Hud::FileOp(what, ok), 2600);
}

/// Comprime los archivos en un ZIP junto al primero (con el tar.exe que trae Windows).
pub fn zip(paths: Vec<String>) {
    std::thread::spawn(move || {
        let Some(first) = paths.first().map(std::path::PathBuf::from) else { return };
        let dir = first.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let stem = if paths.len() == 1 { first.file_stem().and_then(|s| s.to_str()).unwrap_or("Archivo").to_string() } else { i18n::t("Archivos").to_string() };
        let out = unique(&dir, &stem, "zip");
        let ok = zip_to(&paths, &out);
        done(ok, 0, Some(out.to_string_lossy().to_string()));
    });
}

fn zip_to(paths: &[String], out: &std::path::Path) -> bool {
    // Un -C por archivo: dentro del ZIP cada uno va con su nombre, sin la ruta entera
    let mut cmd = std::process::Command::new("tar.exe");
    cmd.arg("-a").arg("-c").arg("-f").arg(out);
    for p in paths {
        let pb = std::path::Path::new(p);
        // «.\nombre»: un archivo que empiece por «-» o «@» nunca se lee como opción ni como lista de tar
        if let (Some(d), Some(n)) = (pb.parent(), pb.file_name()) { cmd.arg("-C").arg(d).arg(std::path::Path::new(".").join(n)); }
    }
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */).status().is_ok_and(|s| s.success()) && out.exists()
}

/// Convierte una imagen a PNG (`png` = true) o a JPG, al lado de la original.
pub fn convert(path: String, png: bool) {
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let src = std::path::PathBuf::from(&path);
        let dir = src.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("imagen").to_string();
        let out = unique(&dir, &stem, if png { "png" } else { "jpg" });
        let ok = encode(&path, &out.to_string_lossy(), png).is_some();
        if !ok { let _ = std::fs::remove_file(&out); }
        done(ok, if png { 1 } else { 2 }, Some(out.to_string_lossy().to_string()));
    });
}

fn encode(src: &str, out: &str, png: bool) -> Option<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(src), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (fmt, container) = if png { (GUID_WICPixelFormat32bppBGRA, GUID_ContainerFormatPng) } else { (GUID_WICPixelFormat24bppBGR, GUID_ContainerFormatJpeg) };
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &fmt, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromFilename(&HSTRING::from(out), GENERIC_WRITE.0).ok()?;
        let enc = wic.CreateEncoder(&container, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut fe: Option<IWICBitmapFrameEncode> = None;
        let mut props = None;
        enc.CreateNewFrame(&mut fe, &mut props).ok()?;
        let fe = fe?;
        fe.Initialize(props.as_ref()).ok()?;
        fe.SetSize(w, h).ok()?;
        let mut pf = fmt;
        fe.SetPixelFormat(&mut pf).ok()?;
        fe.WriteSource(&conv, std::ptr::null()).ok()?;
        fe.Commit().ok()?;
        enc.Commit().ok()?;
        Some(())
    }
}

/// Lee el texto de una imagen con el OCR de Windows (idiomas del perfil) y lo copia.
pub fn ocr(path: String) {
    std::thread::spawn(move || {
        unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
        match ocr_text(&path) {
            Some(t) => {
                deskw::copy_text(&t);
                *live::CLIP.lock().unwrap() = trunc(&t.replace('\n', " "), 26);
                live::show(live::Hud::FileOp(3, true), 2600);
            }
            None => live::show(live::Hud::FileOp(3, false), 2600),
        }
    });
}

/// Texto de una imagen con el OCR de Windows (idiomas del perfil), línea a línea.
fn ocr_text(path: &str) -> Option<String> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
    let file = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(path)).ok()?.join().ok()?;
    let stream = file.OpenAsync(windows::Storage::FileAccessMode::Read).ok()?.join().ok()?;
    let dec = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let bmp = dec.GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied).ok()?.join().ok()?;
    let eng = windows::Media::Ocr::OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    // Línea a línea (el texto de corrido lo junta todo con espacios)
    let res = eng.RecognizeAsync(&bmp).ok()?.join().ok()?;
    let lines = res.Lines().ok()?;
    let mut out = Vec::new();
    for i in 0..lines.Size().unwrap_or(0) { if let Ok(l) = lines.GetAt(i) { out.push(l.Text().map(|t| t.to_string()).unwrap_or_default()); } }
    let t = out.join("\n");
    (!t.trim().is_empty()).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imagenes_y_nombres() {
        assert!(is_image("C:\\x\\Foto.JPG"));
        assert!(is_image("a.webp"));
        assert!(!is_image("informe.pdf"));
        assert!(!is_image("carpeta"));
        let dir = std::env::temp_dir().join(format!("glassbar_fileops_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let a = unique(&dir, "x", "png");
        assert_eq!(a.file_name().unwrap(), "x.png");
        std::fs::write(&a, b"1").unwrap();
        assert_eq!(unique(&dir, "x", "png").file_name().unwrap(), "x (2).png");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Las tres acciones de verdad, sobre copias en una carpeta temporal
    #[test]
    fn convertir_comprimir_y_leer() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let dir = std::env::temp_dir().join(format!("glassbar_ops_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs").join("glassbar-search.png");
        let png = dir.join("captura.png");
        std::fs::copy(&src, &png).unwrap();
        let jpg = dir.join("captura.jpg");
        assert!(encode(&png.to_string_lossy(), &jpg.to_string_lossy(), false).is_some());
        assert!(std::fs::metadata(&jpg).unwrap().len() > 1000);
        let back = dir.join("vuelta.png");
        assert!(encode(&jpg.to_string_lossy(), &back.to_string_lossy(), true).is_some());
        let z = dir.join("todo.zip");
        assert!(zip_to(&[png.to_string_lossy().to_string(), jpg.to_string_lossy().to_string()], &z));
        assert!(std::fs::metadata(&z).unwrap().len() > 1000);
        // Un nombre que parece una opción de tar se comprime como archivo normal
        let raro = dir.join("-raro.png");
        std::fs::copy(&src, &raro).unwrap();
        let z2 = dir.join("raro.zip");
        assert!(zip_to(&[raro.to_string_lossy().to_string()], &z2));
        assert!(std::fs::metadata(&z2).unwrap().len() > 1000);
        // La captura del buscador tiene texto: el OCR tiene que encontrar algo
        let t = ocr_text(&png.to_string_lossy());
        assert!(t.as_ref().is_some_and(|t| t.len() > 5), "OCR: {t:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Vídeos que se pueden comprimir (con ffmpeg, si está instalado).
pub fn is_video(path: &str) -> bool {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv")
}

/// ¿Hay ffmpeg en el PATH? (se mira una vez)
pub fn ffmpeg() -> bool {
    static HAY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAY.get_or_init(|| std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("ffmpeg.exe").is_file())))
}

/// Reduce una imagen a la mitad de ancho y alto (PNG al lado de la original).
pub fn halve(path: String) {
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let src = std::path::PathBuf::from(&path);
        let dir = src.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let stem = format!("{} ({})", src.file_stem().and_then(|s| s.to_str()).unwrap_or("imagen"), i18n::t("mitad"));
        let out = unique(&dir, &stem, "png");
        let ok = scaled(&path, &out.to_string_lossy(), 0.5).is_some();
        if !ok { let _ = std::fs::remove_file(&out); }
        done(ok, 4, Some(out.to_string_lossy().to_string()));
    });
}

fn scaled(src: &str, out: &str, k: f32) -> Option<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(src), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        let sc = wic.CreateBitmapScaler().ok()?;
        sc.Initialize(&frame, nw, nh, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&sc, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromFilename(&HSTRING::from(out), GENERIC_WRITE.0).ok()?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut fe: Option<IWICBitmapFrameEncode> = None;
        let mut props = None;
        enc.CreateNewFrame(&mut fe, &mut props).ok()?;
        let fe = fe?;
        fe.Initialize(props.as_ref()).ok()?;
        fe.SetSize(nw, nh).ok()?;
        let mut pf = GUID_WICPixelFormat32bppBGRA;
        fe.SetPixelFormat(&mut pf).ok()?;
        fe.WriteSource(&conv, std::ptr::null()).ok()?;
        fe.Commit().ok()?;
        enc.Commit().ok()?;
        Some(())
    }
}

/// SHA-256 del archivo, copiado (para comprobar una descarga).
pub fn hash(path: String) {
    std::thread::spawn(move || {
        let ok = match std::fs::read(&path) {
            Ok(b) => { let h = crate::actualizar::sha256(&b); crate::deskw::copy_text(&h); *live::CLIP.lock().unwrap() = format!("{}…", &h[..12]); true }
            Err(_) => false,
        };
        live::show(live::Hud::FileOp(5, ok), 2600);
    });
}

/// Comprime un vídeo con ffmpeg (H.264, calidad 28) en un MP4 al lado del original.
pub fn shrink_video(path: String) {
    std::thread::spawn(move || {
        let src = std::path::PathBuf::from(&path);
        let dir = src.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let stem = format!("{} ({})", src.file_stem().and_then(|s| s.to_str()).unwrap_or("video"), i18n::t("comprimido"));
        let out = unique(&dir, &stem, "mp4");
        use std::os::windows::process::CommandExt;
        let ok = std::process::Command::new("ffmpeg.exe").args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"]).arg(&src)
            .args(["-c:v", "libx264", "-crf", "28", "-preset", "veryfast", "-c:a", "aac", "-b:a", "128k"]).arg(&out)
            .creation_flags(0x0800_0000).status().is_ok_and(|s| s.success()) && out.exists();
        if !ok { let _ = std::fs::remove_file(&out); }
        done(ok, 6, Some(out.to_string_lossy().to_string()));
    });
}

#[cfg(test)]
mod mitad {
    /// Una imagen BMP de 4×2 se reduce a 2×1 y sale un PNG.
    #[test]
    fn mitad_de_una_imagen() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        let dir = std::env::temp_dir();
        let src = dir.join(format!("glassbar_mitad_{}.bmp", std::process::id()));
        let out = dir.join(format!("glassbar_mitad_{}.png", std::process::id()));
        let (w, h) = (4u32, 2u32);
        let mut b = Vec::new();
        b.extend_from_slice(b"BM"); b.extend_from_slice(&(54 + w * h * 4).to_le_bytes()); b.extend_from_slice(&[0; 4]); b.extend_from_slice(&54u32.to_le_bytes());
        b.extend_from_slice(&40u32.to_le_bytes()); b.extend_from_slice(&w.to_le_bytes()); b.extend_from_slice(&h.to_le_bytes()); b.extend_from_slice(&1u16.to_le_bytes()); b.extend_from_slice(&32u16.to_le_bytes());
        b.extend_from_slice(&[0; 24]);
        for _ in 0..w * h { b.extend_from_slice(&[0, 128, 255, 255]); }
        std::fs::write(&src, &b).unwrap();
        assert!(super::scaled(&src.to_string_lossy(), &out.to_string_lossy(), 0.5).is_some());
        let png = std::fs::read(&out).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 1);
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_file(&out);
        assert!(super::is_video("a.MP4") && !super::is_video("a.png"));
    }
}

// ---------------------------------------------------------------- acciones a medida
/// Acciones propias para un archivo: los scripts de `acciones\<extensión>\` y de `acciones\todos\` en la
/// carpeta de Glassbar (.ps1, .cmd, .bat o .exe). El nombre del script es el texto del menú. Se ejecutan
/// con la ruta del archivo como único argumento.
pub fn custom_actions_in(base: &std::path::Path, path: &str) -> Vec<(String, std::path::PathBuf)> {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut v = Vec::new();
    for sub in [ext.as_str(), "todos"] {
        if sub.is_empty() { continue; }
        let Ok(rd) = std::fs::read_dir(base.join(sub)) else { continue };
        let mut here: Vec<(String, std::path::PathBuf)> = rd.flatten().filter_map(|e| {
            let p = e.path();
            let x = p.extension()?.to_str()?.to_ascii_lowercase();
            if !matches!(x.as_str(), "ps1" | "cmd" | "bat" | "exe") || !p.is_file() { return None; }
            Some((p.file_stem()?.to_string_lossy().into_owned(), p))
        }).collect();
        here.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        v.extend(here);
    }
    v.truncate(12);
    v
}

pub fn custom_actions(path: &str) -> Vec<(String, std::path::PathBuf)> {
    custom_actions_in(std::path::Path::new(&(sys::config_dir() + "\\acciones")), path)
}

/// Ejecuta una acción a medida sobre el archivo (sin ventana para los .ps1; los .cmd y .bat, la suya).
pub fn run_custom(script: std::path::PathBuf, path: String) {
    use std::os::windows::process::CommandExt;
    let x = script.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let r = match x.as_str() {
        "ps1" => std::process::Command::new("powershell.exe").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script).arg(&path).creation_flags(0x0800_0000).spawn(),
        // (.cmd y .bat también directos: Rust escapa el argumento para cmd y se niega si no puede hacerlo
        // con seguridad; pasarlo por «cmd /c» dejaba que un nombre con «&» ejecutara otra cosa)
        _ => std::process::Command::new(&script).arg(&path).spawn(),
    };
    if r.is_err() { live::show(live::Hud::FileOp(7, false), 2600); }
}

#[cfg(test)]
mod a_medida {
    #[test]
    fn acciones_por_extension() {
        let base = std::env::temp_dir().join(format!("glassbar_acciones_{}", std::process::id()));
        std::fs::create_dir_all(base.join("png")).unwrap();
        std::fs::create_dir_all(base.join("todos")).unwrap();
        for f in ["png/Subir.ps1", "png/b nota.txt", "png/Abrir en Paint.cmd", "todos/Copiar ruta.bat"] { std::fs::write(base.join(f), "").unwrap(); }
        let v: Vec<String> = super::custom_actions_in(&base, "C:\\x\\foto.PNG").into_iter().map(|x| x.0).collect();
        assert_eq!(v, ["Abrir en Paint", "Subir", "Copiar ruta"]);
        let v: Vec<String> = super::custom_actions_in(&base, "C:\\x\\notas.txt").into_iter().map(|x| x.0).collect();
        assert_eq!(v, ["Copiar ruta"]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
