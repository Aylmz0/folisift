//! Native PDF internal-destination links.
//!
//! `liteparse_pdfium::Page::links` intentionally reports URI links only. TOC
//! validation needs GoTo/named destinations, so this module reads them through
//! the pinned PDFium bindings. No host post-processing or PyMuPDF is involved.

use std::ffi::CString;
use std::path::Path;

use liteparse_pdfium_sys::dynamic::pdfium;
use serde::Serialize;

use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InternalLink {
    pub page: usize,
    pub dest_page: usize,
    pub dest_y: Option<f64>,
    pub rect: [f64; 4],
}

/// Read internal GoTo/named link destinations from every page.
pub fn internal_links(path: &Path) -> Result<Vec<InternalLink>> {
    let text = path.to_str().ok_or_else(|| Error::Parse {
        path: path.to_path_buf(),
        message: "PDF path is not valid UTF-8".to_string(),
    })?;
    let path = CString::new(text).map_err(|_| Error::Parse {
        path: path.to_path_buf(),
        message: "PDF path contains NUL".to_string(),
    })?;
    // The shared PDFium bindings are initialised by crate::pdfium::init.
    let api = pdfium();
    let document = unsafe { (api.FPDF_LoadDocument)(path.as_ptr(), std::ptr::null()) };
    if document.is_null() {
        return Err(Error::Parse {
            path: path.into_string().unwrap_or_default().into(),
            message: "PDFium could not load the document for link inspection".to_string(),
        });
    }
    let mut out = Vec::new();
    let page_count = unsafe { (api.FPDF_GetPageCount)(document) }.max(0);
    for index in 0..page_count {
        let page = unsafe { (api.FPDF_LoadPage)(document, index) };
        if page.is_null() {
            continue;
        }
        let mut cursor = 0;
        let mut link = std::ptr::null_mut();
        while unsafe { (api.FPDFLink_Enumerate)(page, &mut cursor, &mut link) } != 0 {
            let action = unsafe { (api.FPDFLink_GetAction)(link) };
            if action.is_null() {
                continue;
            }
            let dest = unsafe { (api.FPDFAction_GetDest)(document, action) };
            if dest.is_null() {
                continue;
            }
            let dest_page = unsafe { (api.FPDFDest_GetDestPageIndex)(document, dest) };
            let mut has_x = 0;
            let mut has_y = 0;
            let mut has_zoom = 0;
            let mut x = 0.0;
            let mut y = 0.0;
            let mut zoom = 0.0;
            let has_location = unsafe {
                (api.FPDFDest_GetLocationInPage)(
                    dest,
                    &mut has_x,
                    &mut has_y,
                    &mut has_zoom,
                    &mut x,
                    &mut y,
                    &mut zoom,
                )
            };
            let mut rect = liteparse_pdfium_sys::FS_RECTF::default();
            unsafe { (api.FPDFLink_GetAnnotRect)(link, &mut rect) };
            out.push(InternalLink {
                page: index as usize + 1,
                dest_page: dest_page.max(0) as usize + 1,
                dest_y: if has_location != 0 && has_y != 0 {
                    Some(f64::from(y))
                } else {
                    None
                },
                rect: [
                    f64::from(rect.left),
                    f64::from(rect.top),
                    f64::from(rect.right),
                    f64::from(rect.bottom),
                ],
            });
        }
        unsafe { (api.FPDF_ClosePage)(page) };
    }
    unsafe { (api.FPDF_CloseDocument)(document) };
    out.sort_by(|left, right| {
        left.page
            .cmp(&right.page)
            .then(left.rect[0].total_cmp(&right.rect[0]))
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_link_fields_are_serializable() {
        let link = InternalLink {
            page: 2,
            dest_page: 1,
            dest_y: Some(700.0),
            rect: [1.0, 2.0, 3.0, 4.0],
        };
        let value = serde_json::to_value(link).expect("json");
        assert_eq!(value["dest_page"], 1);
        assert_eq!(value["dest_y"], 700.0);
    }
}
