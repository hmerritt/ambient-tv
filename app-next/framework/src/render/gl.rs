//! Minimal, directly linked EGL and GLES 2 interface. Used only by the render thread.
use std::{
    ffi::{c_char, c_void, CStr},
    ptr,
};
type Handle = *mut c_void;
#[link(name = "EGL")]
extern "C" {
    fn eglGetDisplay(id: Handle) -> Handle;
    fn eglInitialize(d: Handle, a: *mut i32, b: *mut i32) -> u32;
    fn eglChooseConfig(
        d: Handle,
        attrs: *const i32,
        config: *mut Handle,
        n: i32,
        count: *mut i32,
    ) -> u32;
    fn eglCreateWindowSurface(d: Handle, c: Handle, w: Handle, a: *const i32) -> Handle;
    fn eglCreateContext(d: Handle, c: Handle, s: Handle, a: *const i32) -> Handle;
    fn eglMakeCurrent(d: Handle, a: Handle, b: Handle, c: Handle) -> u32;
    fn eglSwapBuffers(d: Handle, s: Handle) -> u32;
    fn eglDestroySurface(d: Handle, s: Handle) -> u32;
    fn eglDestroyContext(d: Handle, c: Handle) -> u32;
    fn eglReleaseThread() -> u32;
}
#[link(name = "GLESv2")]
extern "C" {
    fn glCreateShader(t: u32) -> u32;
    fn glShaderSource(s: u32, n: i32, code: *const *const c_char, len: *const i32);
    fn glCompileShader(s: u32);
    fn glGetShaderiv(s: u32, p: u32, i: *mut i32);
    fn glDeleteShader(s: u32);
    fn glCreateProgram() -> u32;
    fn glAttachShader(p: u32, s: u32);
    fn glBindAttribLocation(p: u32, i: u32, s: *const c_char);
    fn glLinkProgram(p: u32);
    fn glGetProgramiv(s: u32, p: u32, i: *mut i32);
    fn glUseProgram(p: u32);
    fn glGetUniformLocation(p: u32, name: *const c_char) -> i32;
    fn glUniformMatrix4fv(loc: i32, n: i32, t: u8, m: *const f32);
    fn glUniform4f(l: i32, x: f32, y: f32, z: f32, w: f32);
    fn glVertexAttribPointer(i: u32, n: i32, t: u32, norm: u8, stride: i32, data: *const c_void);
    fn glEnableVertexAttribArray(i: u32);
    fn glDrawArrays(m: u32, start: i32, count: i32);
    fn glEnable(cap: u32);
    fn glBlendFunc(src: u32, dst: u32);
    pub(super) fn glViewport(x: i32, y: i32, w: i32, h: i32);
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glClear(bits: u32);
    fn glGenTextures(n: i32, t: *mut u32);
    fn glBindTexture(target: u32, id: u32);
    fn glTexParameteri(t: u32, k: u32, v: i32);
    fn glDeleteTextures(n: i32, t: *const u32);
    fn glTexImage2D(
        t: u32,
        level: i32,
        fmt: i32,
        w: i32,
        h: i32,
        border: i32,
        format: u32,
        ty: u32,
        data: *const c_void,
    );
    #[cfg(feature = "media-codec")]
    fn glCopyTexImage2D(t: u32, level: i32, fmt: u32, x: i32, y: i32, w: i32, h: i32, border: i32);
    fn glGetError() -> u32;
    fn glGetString(s: u32) -> *const i8;
}
use crate::Rect;
pub const IMAGE: u32 = 0x0DE1;
pub const EXTERNAL: u32 = 0x8D65;
pub const IDENTITY: [f32; 16] = [
    1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
];
const VERT:&str="attribute vec4 pos; attribute float opacity;
uniform mat4 transform; varying vec2 uv; varying float alpha;
void main(){ gl_Position=vec4(pos.xy,0.,1.); uv=(transform*vec4(pos.zw,0.,1.)).xy; alpha=opacity; }";
struct Program {
    id: u32,
    tint: i32,
    matrix: i32,
}
impl Program {
    unsafe fn new(external: bool) -> Option<Self> {
        let frag = if external {
            "#extension GL_OES_EGL_image_external : require\nprecision mediump float; uniform samplerExternalOES tex;"
        } else {
            "precision mediump float; uniform sampler2D tex;"
        };
        let frag = format!(
            "{frag} uniform vec4 tint; varying vec2 uv; varying float alpha;
            void main(){{gl_FragColor=texture2D(tex,uv)*tint*alpha;}}"
        );
        let id = glCreateProgram();
        for (ty, src) in [(0x8B31, VERT), (0x8B30, frag.as_str())] {
            let shader = glCreateShader(ty);
            glShaderSource(shader, 1, &src.as_ptr().cast(), &(src.len() as i32));
            glCompileShader(shader);
            let mut ok = 0;
            glGetShaderiv(shader, 0x8B81, &mut ok);
            if ok == 0 {
                return None;
            }
            glAttachShader(id, shader);
            glDeleteShader(shader);
        }
        glBindAttribLocation(id, 0, c"pos".as_ptr());
        glBindAttribLocation(id, 1, c"opacity".as_ptr());
        glLinkProgram(id);
        let mut ok = 0;
        glGetProgramiv(id, 0x8B82, &mut ok);
        if ok == 0 {
            return None;
        }
        Some(Self {
            id,
            tint: glGetUniformLocation(id, c"tint".as_ptr()),
            matrix: glGetUniformLocation(id, c"transform".as_ptr()),
        })
    }
}
pub(super) struct Device {
    display: Handle,
    surface: Handle,
    context: Handle,
    standard: Program,
    external: Option<Program>,
}
pub struct Texture {
    pub id: u32,
    pub w: f32,
    pub h: f32,
    pub target: u32,
    pub transform: [f32; 16],
}
impl Drop for Texture {
    fn drop(&mut self) {
        unsafe { glDeleteTextures(1, &self.id) }
    }
}
impl Texture {
    pub unsafe fn empty(target: u32, w: i32, h: i32) -> Self {
        let mut id = 0;
        glGenTextures(1, &mut id);
        glBindTexture(target, id);
        for (key, val) in [
            (0x2801, 0x2601),
            (0x2800, 0x2601),
            (0x2802, 0x812F),
            (0x2803, 0x812F),
        ] {
            glTexParameteri(target, key, val);
        }
        Self {
            id,
            target,
            w: w as f32,
            h: h as f32,
            transform: IDENTITY,
        }
    }
    pub unsafe fn pixels(w: i32, h: i32, data: *const c_void) -> Option<Self> {
        let tex = Self::empty(IMAGE, w, h);
        glTexImage2D(IMAGE, 0, 0x1908, w, h, 0, 0x1908, 0x1401, data);
        (glGetError() == 0).then_some(tex)
    }
    #[cfg(feature = "media-codec")]
    pub unsafe fn snapshot(w: i32, h: i32) -> Option<Self> {
        let mut t = Self::empty(IMAGE, w, h);
        glCopyTexImage2D(IMAGE, 0, 0x1908, 0, 0, w, h, 0);
        t.transform[5] = -1.;
        t.transform[13] = 1.;
        (glGetError() == 0).then_some(t)
    }
}
pub fn clear(color: u32) {
    let [r, g, b] = rgb(color);
    unsafe {
        glClearColor(r, g, b, 1.);
        glClear(0x4000);
    }
}
pub(super) fn rgb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((c >> s) & 255) as f32 / 255.)
}
impl Device {
    pub unsafe fn new(window: Handle) -> Option<Self> {
        let n = ptr::null_mut();
        // EGLDisplay is process-wide. Do not terminate another active host's display.
        let display = eglGetDisplay(n);
        if eglInitialize(display, ptr::null_mut(), ptr::null_mut()) == 0 {
            return None;
        }
        let attrs = [
            0x3033, 4, 0x3040, 4, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3038,
        ];
        let mut config = n;
        let mut count = 0;
        if eglChooseConfig(display, attrs.as_ptr(), &mut config, 1, &mut count) == 0 || count == 0 {
            return None;
        }
        let surface = eglCreateWindowSurface(display, config, window, ptr::null());
        if surface.is_null() {
            return None;
        }
        let context = eglCreateContext(display, config, n, [0x3098, 2, 0x3038].as_ptr());
        if eglMakeCurrent(display, surface, surface, context) == 0 {
            eglDestroyContext(display, context);
            eglDestroySurface(display, surface);
            return None;
        }
        let Some(standard) = Program::new(false) else {
            eglMakeCurrent(display, n, n, n);
            eglDestroySurface(display, surface);
            eglDestroyContext(display, context);
            eglReleaseThread();
            return None;
        };
        let extensions = glGetString(0x1F03);
        let external = if cfg!(feature = "media-codec")
            && !extensions.is_null()
            && CStr::from_ptr(extensions.cast())
                .to_bytes()
                .split(|x| *x == 32)
                .any(|x| x == b"GL_OES_EGL_image_external")
        {
            Program::new(true)
        } else {
            None
        };
        glEnableVertexAttribArray(0);
        glEnableVertexAttribArray(1);
        glEnable(0x0BE2);
        glBlendFunc(1, 0x0303); // Android bitmaps use premultiplied alpha
        Some(Self {
            display,
            surface,
            context,
            standard,
            external,
        })
    }
    pub fn present(&self) -> bool {
        unsafe { eglSwapBuffers(self.display, self.surface) != 0 }
    }
    #[cfg(feature = "media-codec")]
    pub fn video(&self) -> bool {
        self.external.is_some()
    }
    #[allow(clippy::too_many_arguments)]
    pub fn quad(
        &self,
        tex: &Texture,
        Rect(x, y, w, h): Rect,
        Rect(u, v, du, dv): Rect,
        color: u32,
        top: f32,
        bottom: f32,
        screen: [f32; 2],
    ) {
        let Some(p) = (if tex.target == EXTERNAL {
            self.external.as_ref()
        } else {
            Some(&self.standard)
        }) else {
            return;
        };
        let (l, r, t, b) = (
            x * 2. / screen[0] - 1.,
            (x + w) * 2. / screen[0] - 1.,
            1. - y * 2. / screen[1],
            1. - (y + h) * 2. / screen[1],
        );
        let data = [
            l,
            t,
            u,
            v,
            top,
            l,
            b,
            u,
            v + dv,
            bottom,
            r,
            t,
            u + du,
            v,
            top,
            r,
            b,
            u + du,
            v + dv,
            bottom,
        ];
        let [red, green, blue] = rgb(color);
        unsafe {
            glUseProgram(p.id);
            glBindTexture(tex.target, tex.id);
            glUniformMatrix4fv(p.matrix, 1, 0, tex.transform.as_ptr());
            glUniform4f(p.tint, red, green, blue, 1.);
            glVertexAttribPointer(0, 4, 0x1406, 0, 20, data.as_ptr().cast());
            glVertexAttribPointer(1, 1, 0x1406, 0, 20, data.as_ptr().add(4).cast());
            glDrawArrays(5, 0, 4);
        }
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            let n = ptr::null_mut();
            eglMakeCurrent(self.display, n, n, n);
            eglDestroySurface(self.display, self.surface);
            eglDestroyContext(self.display, self.context);
            eglReleaseThread();
        }
    }
}
