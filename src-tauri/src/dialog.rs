//! Native Windows file dialogs. The WebView file input does not expose a real path.

#[cfg(windows)]
mod windows_dialog {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
        OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    const BUFFER_LEN: usize = 32 * 1024;

    pub fn pick_open_file(
        title: &str,
        filter_label: &str,
        filter_pattern: &str,
    ) -> Result<Option<String>, String> {
        let mut file_buf = vec![0u16; BUFFER_LEN];
        let filter = wide(&format!(
            "{filter_label}\0{filter_pattern}\0所有文件\0*.*\0"
        ));
        let title = wide(title);
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            lpstrFile: file_buf.as_mut_ptr(),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: title.as_ptr(),
            Flags: OFN_EXPLORER
                | OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_HIDEREADONLY
                | OFN_NOCHANGEDIR,
            ..OPENFILENAMEW::default()
        };
        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return Ok(None);
        }
        let end = file_buf
            .iter()
            .position(|ch| *ch == 0)
            .unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..end]);
        if path.is_empty() {
            Ok(None)
        } else {
            Ok(Some(path))
        }
    }

    pub fn pick_open_files() -> Result<Option<Vec<String>>, String> {
        let mut file_buf = vec![0u16; BUFFER_LEN];
        let filter = wide("所有文件\0*.*\0");
        let title = wide("选择要上传的文件");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            lpstrFile: file_buf.as_mut_ptr(),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: title.as_ptr(),
            Flags: OFN_EXPLORER
                | OFN_ALLOWMULTISELECT
                | OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_HIDEREADONLY
                | OFN_NOCHANGEDIR,
            ..OPENFILENAMEW::default()
        };
        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return Ok(None);
        }
        Ok(Some(parse_open_buffer(&file_buf)))
    }

    pub fn pick_save_path(suggested: &str) -> Result<Option<String>, String> {
        let mut file_buf = vec![0u16; BUFFER_LEN];
        let suggested = sanitize_file_name(suggested);
        let encoded: Vec<u16> = suggested.encode_utf16().collect();
        if encoded.len() + 1 >= file_buf.len() {
            return Err("文件名过长".into());
        }
        file_buf[..encoded.len()].copy_from_slice(&encoded);
        let filter = wide("所有文件\0*.*\0");
        let title = wide("保存下载文件");
        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            lpstrFile: file_buf.as_mut_ptr(),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: title.as_ptr(),
            Flags: OFN_EXPLORER
                | OFN_OVERWRITEPROMPT
                | OFN_PATHMUSTEXIST
                | OFN_HIDEREADONLY
                | OFN_NOCHANGEDIR,
            ..OPENFILENAMEW::default()
        };
        let ok = unsafe { GetSaveFileNameW(&mut ofn) };
        if ok == 0 {
            return Ok(None);
        }
        let end = file_buf
            .iter()
            .position(|ch| *ch == 0)
            .unwrap_or(file_buf.len());
        let path = String::from_utf16_lossy(&file_buf[..end]);
        if path.is_empty() {
            Ok(None)
        } else {
            Ok(Some(path))
        }
    }

    fn parse_open_buffer(buf: &[u16]) -> Vec<String> {
        let mut parts = Vec::new();
        let mut start = 0usize;
        for (index, ch) in buf.iter().enumerate() {
            if *ch == 0 {
                if index == start {
                    break;
                }
                parts.push(String::from_utf16_lossy(&buf[start..index]));
                start = index + 1;
            }
        }
        if parts.len() <= 1 {
            return parts;
        }
        let dir = parts[0].trim_end_matches(['\\', '/']).to_string();
        parts
            .into_iter()
            .skip(1)
            .map(|name| format!("{dir}\\{name}"))
            .collect()
    }

    fn sanitize_file_name(name: &str) -> String {
        let cleaned: String = name
            .chars()
            .map(|ch| match ch {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => ch,
            })
            .collect();
        if cleaned.trim().is_empty() {
            "download".into()
        } else {
            cleaned
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

pub async fn pick_open_files() -> Result<Option<Vec<String>>, String> {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(windows_dialog::pick_open_files)
            .await
            .map_err(|_| "无法打开文件选择框".to_string())?
    }
    #[cfg(not(windows))]
    {
        Err("当前系统不支持文件选择".into())
    }
}

pub async fn pick_private_key() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(|| {
            windows_dialog::pick_open_file("选择私钥文件", "私钥文件", "*.pem;*.key;id_*;*.ppk")
        })
        .await
        .map_err(|_| "无法打开文件选择框".to_string())?
    }
    #[cfg(not(windows))]
    {
        Err("当前系统不支持文件选择".into())
    }
}

pub async fn pick_save_path(suggested: String) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(move || windows_dialog::pick_save_path(&suggested))
            .await
            .map_err(|_| "无法打开保存对话框".to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = suggested;
        Err("当前系统不支持文件选择".into())
    }
}
