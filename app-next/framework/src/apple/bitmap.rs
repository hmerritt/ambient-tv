//! Decode photos on workers with ImageIO. Only premultiplied BGRA bytes
//! cross into the renderer. Core Text uses the same format for cached labels.
use core_foundation::{
    attributed_string::CFMutableAttributedString,
    base::{CFRange, CFRelease, TCFType},
    boolean::CFBoolean,
    dictionary::CFDictionary,
    number::CFNumber,
    string::{CFString, CFStringRef},
    url::CFURL,
};
use core_graphics::{
    base::*,
    color_space::CGColorSpace,
    context::CGContext,
    geometry::{CGPoint, CGRect, CGSize},
    image::CGImage,
};
use core_text::{font::CTFont, line::CTLine, string_attributes::*};
use foreign_types::ForeignType;
use std::{ffi::c_void, path::Path, ptr};

#[link(name = "ImageIO", kind = "framework")]
extern "C" {
    fn CGImageSourceCreateWithURL(url: *const c_void, options: *const c_void) -> *const c_void;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: *const c_void,
        index: usize,
        options: *const c_void,
    ) -> *mut core_graphics::sys::CGImage;
    static kCGImageSourceCreateThumbnailFromImageAlways: CFStringRef;
    static kCGImageSourceCreateThumbnailWithTransform: CFStringRef;
    static kCGImageSourceThumbnailMaxPixelSize: CFStringRef;
}

pub struct Bitmap {
    pub(super) w: usize,
    pub(super) h: usize,
    pub(super) pixels: Vec<u8>,
}
impl Bitmap {
    fn draw(w: usize, h: usize, draw: impl FnOnce(&CGContext)) -> Self {
        let mut pixels = vec![0; w * h * 4];
        let context = CGContext::create_bitmap_context(
            Some(pixels.as_mut_ptr().cast()),
            w,
            h,
            8,
            w * 4,
            &CGColorSpace::create_device_rgb(),
            kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst,
        );
        draw(&context);
        drop(context);
        Self { w, h, pixels }
    }
    pub fn read(path: &Path, max_edge: i32) -> Option<Self> {
        let url = CFURL::from_path(path, false)?;
        // The source is owned for the duration of the thumbnail request. A
        // thumbnail applies EXIF orientation and bounds even a very large JPEG.
        let image = unsafe {
            let yes = CFBoolean::true_value().as_CFType();
            let opts = CFDictionary::from_CFType_pairs(&[
                (
                    CFString::wrap_under_get_rule(kCGImageSourceCreateThumbnailFromImageAlways),
                    yes.clone(),
                ),
                (
                    CFString::wrap_under_get_rule(kCGImageSourceCreateThumbnailWithTransform),
                    yes,
                ),
                (
                    CFString::wrap_under_get_rule(kCGImageSourceThumbnailMaxPixelSize),
                    CFNumber::from(max_edge.clamp(1, 6144)).as_CFType(),
                ),
            ]);
            let source = CGImageSourceCreateWithURL(url.as_CFTypeRef(), ptr::null());
            if source.is_null() {
                return None;
            }
            let image = CGImageSourceCreateThumbnailAtIndex(source, 0, opts.as_CFTypeRef());
            CFRelease(source);
            if image.is_null() {
                return None;
            }
            CGImage::from_ptr(image)
        };
        let (w, h) = (image.width(), image.height());
        if w == 0 || h == 0 || w > 6144 || h > 6144 {
            return None;
        }
        Some(Self::draw(w, h, |c| {
            c.draw_image(
                CGRect::new(&CGPoint::new(0., 0.), &CGSize::new(w as _, h as _)),
                &image,
            )
        }))
    }
    pub(super) fn label(font: &CTFont, text: &str, size: f32, limit: f32) -> Self {
        let font = font.clone_with_font_size(size as _);
        let line_for = |value: &str| {
            let mut s = CFMutableAttributedString::new();
            s.replace_str(&CFString::new(value), CFRange::init(0, 0));
            let range = CFRange::init(0, s.char_len());
            unsafe {
                s.set_attribute(range, kCTFontAttributeName, &font);
                s.set_attribute(
                    range,
                    kCTForegroundColorFromContextAttributeName,
                    &CFBoolean::true_value(),
                );
            }
            CTLine::new_with_attributed_string(s.as_concrete_TypeRef())
        };
        let mut value: String = text.chars().take(512).collect();
        let mut line = line_for(&value);
        let limit = (limit as f64 - 4.).clamp(1., 8192.);
        if line.get_typographic_bounds().width > limit {
            let mut n = 0;
            let mut hi = value.chars().count();
            while n < hi {
                let mid = (n + hi).div_ceil(2);
                let short = format!("{}…", value.chars().take(mid).collect::<String>());
                if line_for(&short).get_typographic_bounds().width <= limit {
                    n = mid
                } else {
                    hi = mid - 1
                }
            }
            value = value.chars().take(n).collect();
            value.push('…');
            line = line_for(&value);
        }
        let b = line.get_typographic_bounds();
        let w = b.width.min(limit).ceil() as usize + 4;
        let h = (b.ascent + b.descent).ceil() as usize + 4;
        Self::draw(w, h, |c| {
            c.set_rgb_fill_color(1., 1., 1., 1.);
            c.set_text_position(2., b.descent.ceil() + 2.);
            line.draw(c)
        })
    }
}
