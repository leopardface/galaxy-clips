// OBS Studio Rust v1.0.0, Windows x64. All owning handles stay on the main thread.
use super::*;
use libloading::Library;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    ptr::null_mut as nil,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
type P = *mut c_void;
type S = *const c_char;
type Callback = unsafe extern "C" fn(P, P);
#[repr(C)]
struct Video {
    gpu: S,
    num: u32,
    den: u32,
    w: u32,
    h: u32,
    ow: u32,
    oh: u32,
    format: u32,
    adapter: u32,
    convert: bool,
    space: u32,
    range: u32,
    scale: u32,
}
#[repr(C)]
struct Frame {
    planes: [*const u8; 8],
    stride: [u32; 8],
    time: u64,
}
fn cs(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
macro_rules! api{
($($name:ident($($ty:ty),*) $(->$ret:ty)?;)+)=>{
struct Api{_lib:Library,$($name:unsafe extern "C" fn($($ty),*) $(->$ret)?,)+}
impl Api{unsafe fn load(path:&Path)->Res<Self>{
let lib=Library::new(path).map_err(|e|format!("Run SETUP first. OBS Rust: {e}"))?;
Ok(Self{$($name:*lib.get(stringify!($name).as_bytes()).map_err(|e|format!("{}: {e}",stringify!($name)))?,)+ _lib:lib})
}}}}
api! {
obs_startup(S,S,P)->bool;obs_shutdown();obs_add_data_path(S);obs_reset_video(*const Video)->i32;obs_reset_audio(*const u32)->bool;
obs_open_module(*mut P,S,S)->i32;obs_init_module(P)->bool;obs_post_load_modules();
obs_data_create_from_json(S)->P;obs_data_release(P);
obs_source_create(S,S,P,P)->P;obs_source_get_display_name(S)->S;obs_source_release(P);obs_source_get_width(P)->u32;
obs_scene_create(S)->P;obs_scene_release(P);obs_scene_add(P,P)->P;obs_scene_get_source(P)->P;obs_sceneitem_set_bounds(P,*const f32);obs_sceneitem_set_bounds_type(P,u32);obs_sceneitem_set_alignment(P,u32);
obs_set_output_source(u32,P);
obs_video_encoder_create(S,S,P,P)->P;obs_audio_encoder_create(S,S,P,usize,P)->P;obs_encoder_release(P);obs_encoder_set_video(P,P);obs_encoder_set_audio(P,P);obs_get_video()->P;obs_get_audio()->P;
obs_output_create(S,S,P,P)->P;obs_output_release(P);obs_output_set_video_encoder(P,P);obs_output_set_audio_encoder(P,P,usize);
obs_output_start(P)->bool;obs_output_active(P)->bool;obs_output_stop(P);obs_output_force_stop(P);obs_output_get_last_error(P)->S;
obs_output_get_proc_handler(P)->P;proc_handler_call(P,S,P)->bool;obs_output_get_signal_handler(P)->P;signal_handler_connect(P,S,Callback,P);
obs_add_raw_video_callback(*const u32,Callback,P);obs_remove_raw_video_callback(Callback,P);
}
static SAVED: AtomicBool = AtomicBool::new(false);
unsafe extern "C" fn saved(_: P, _: P) {
    SAVED.store(true, Ordering::Release)
}
struct Shot {
    width: u32,
    height: u32,
    tx: std::sync::mpsc::SyncSender<Vec<u8>>,
    taken: AtomicBool,
}
unsafe extern "C" fn frame(ptr: P, data: P) {
    let s = &*(ptr as *const Shot);
    let f = &*(data as *const Frame);
    if f.planes[0].is_null() || f.stride[0] < 4 * s.width || s.taken.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut bytes = Vec::with_capacity((4 * s.width * s.height) as usize);
    for y in 0..s.height {
        bytes.extend_from_slice(std::slice::from_raw_parts(
            f.planes[0].add(y as usize * f.stride[0] as usize),
            4 * s.width as usize,
        ))
    }
    let _ = s.tx.try_send(bytes);
}
pub struct Engine {
    api: Api,
    scene: P,
    source: P,
    audio: P,
    v: P,
    a: P,
    replay: P,
    full: P,
    pub name: String,
    root: PathBuf,
    recording_format: String,
    canvas: [u32; 2],
    initialized: bool,
}
fn check(p: P, n: &str) -> Res<P> {
    if p.is_null() {
        Err(format!("OBS Rust could not create {n}"))
    } else {
        Ok(p)
    }
}
impl Engine {
    pub fn new(c: &Config) -> Res<Self> {
        unsafe {
            let bin = std::env::current_exe()
                .map_err(err)?
                .parent()
                .unwrap()
                .to_path_buf();
            if !bin.join("obs.dll").exists() {
                return Err(
                    "Run the Galaxy Clips Rust installer to install OBS Studio Rust".into(),
                );
            }
            let dir: Vec<u16> = bin.to_string_lossy().encode_utf16().chain([0]).collect();
            windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW(dir.as_ptr());
            std::env::set_current_dir(&bin).map_err(err)?;
            let api = Api::load(&bin.join("obs.dll"))?;
            let mut e = Self {
                api,
                scene: nil(),
                source: nil(),
                audio: nil(),
                v: nil(),
                a: nil(),
                replay: nil(),
                full: nil(),
                name: String::new(),
                root: c.root.clone(),
                recording_format: c.recording_format.clone(),
                canvas: c.canvas,
                initialized: false,
            };
            let b = &e.api;
            let settings = config_path().with_file_name("RustModules");
            fs::create_dir_all(&settings).map_err(err)?;
            if !(b.obs_startup)(
                c"en-US".as_ptr(),
                cs(&settings.to_string_lossy()).as_ptr(),
                nil(),
            ) {
                return Err("OBS startup failed".into());
            }
            e.initialized = true;
            (b.obs_add_data_path)(c"../../data/libobs".as_ptr());
            if !(b.obs_reset_audio)([48000u32, 2].as_ptr()) {
                return Err("Audio initialization failed".into());
            }
            let video = Video {
                gpu: c"libobs-d3d11".as_ptr(),
                num: c.fps,
                den: 1,
                w: c.canvas[0],
                h: c.canvas[1],
                ow: c.size[0],
                oh: c.size[1],
                format: 2,
                adapter: 0,
                convert: true,
                space: 2,
                range: 1,
                scale: 2,
            };
            let code = (b.obs_reset_video)(&video);
            if code != 0 {
                return Err(format!("D3D11 setup failed: {code}"));
            }
            for plugin in [
                "obs-ffmpeg",
                "obs-x264",
                "win-capture",
                "win-wasapi",
                "obs-nvenc",
            ] {
                if plugin == "obs-nvenc" && c.encoder == "obs_x264" {
                    continue;
                }
                let dir = format!("../../core/{plugin}");
                let mut module = nil();
                let code = (b.obs_open_module)(
                    &mut module,
                    cs(&format!("{dir}/{plugin}.dll")).as_ptr(),
                    cs(&format!("{dir}/data")).as_ptr(),
                );
                if code != 0 || module.is_null() || !(b.obs_init_module)(module) {
                    return Err(format!("Failed to load {plugin} ({code})"));
                }
            }
            (b.obs_post_load_modules)();
            Ok(e)
        }
    }
    unsafe fn data(&self, v: Value) -> Res<P> {
        check(
            (self.api.obs_data_create_from_json)(cs(&v.to_string()).as_ptr()),
            "settings",
        )
    }
    unsafe fn input(&self, id: &str, val: Value) -> Res<P> {
        let b = &self.api;
        let k = cs(id);
        if (b.obs_source_get_display_name)(k.as_ptr()).is_null() {
            return Err(format!("Source unavailable: {id}"));
        }
        let d = self.data(val)?;
        let p = (b.obs_source_create)(k.as_ptr(), k.as_ptr(), d, nil());
        (b.obs_data_release)(d);
        check(p, id)
    }
    pub fn start(&mut self, c: &Config, name: String, window: &str) -> Res<()> {
        self.stop();
        self.name = name;
        let r = unsafe { self.begin(c, window) };
        if r.is_err() {
            self.stop()
        }
        r
    }
    unsafe fn begin(&mut self, c: &Config, window: &str) -> Res<()> {
        let b = &self.api;
        self.scene = check((b.obs_scene_create)(c"Galaxy".as_ptr()), "scene")?;
        self.source = if c.display {
            self.input("monitor_capture", json!({"capture_cursor":c.cursor}))?
        } else {
            if window.is_empty() {
                return Err("Select a running game first".into());
            }
            self.input("game_capture",json!({"capture_mode":"window","window":window,"priority":2,"capture_cursor":c.cursor,"anti_cheat_hook":true}))?
        };
        let item = check((b.obs_scene_add)(self.scene, self.source), "scene item")?;
        (b.obs_sceneitem_set_alignment)(item, 5);
        (b.obs_sceneitem_set_bounds_type)(item, 2);
        (b.obs_sceneitem_set_bounds)(item, [c.canvas[0] as f32, c.canvas[1] as f32].as_ptr());
        (b.obs_set_output_source)(0, (b.obs_scene_get_source)(self.scene));
        if c.audio != "Muted" {
            self.audio = if c.audio == "Desktop" {
                self.input("wasapi_output_capture", json!({"device_id":"default"}))?
            } else {
                if window.is_empty() {
                    return Err("Game audio requires a selected window".into());
                }
                self.input(
                    "wasapi_process_output_capture",
                    json!({"window":window,"priority":2}),
                )?
            };
            (b.obs_set_output_source)(1, self.audio);
        }
        let mut settings = json!({"rate_control":"CBR","bitrate":c.bitrate,"keyint_sec":2});
        if c.encoder == "obs_x264" {
            settings["preset"] = json!("veryfast")
        }
        let d = self.data(settings)?;
        self.v = (b.obs_video_encoder_create)(cs(&c.encoder).as_ptr(), c"Video".as_ptr(), d, nil());
        (b.obs_data_release)(d);
        check(self.v, "video encoder. Try x264")?;
        (b.obs_encoder_set_video)(self.v, (b.obs_get_video)());
        let d = self.data(json!({"bitrate":160}))?;
        self.a =
            (b.obs_audio_encoder_create)(c"ffmpeg_aac".as_ptr(), c"Audio".as_ptr(), d, 0, nil());
        (b.obs_data_release)(d);
        check(self.a, "AAC encoder")?;
        (b.obs_encoder_set_audio)(self.a, (b.obs_get_audio)());
        let dir = self.dir(0)?;
        SAVED.store(false, Ordering::Release);
        self.replay=self.output("replay_buffer",json!({"directory":dir,"format":"Replay %CCYY-%MM-%DD %hh-%mm-%ss","extension":c.recording_format,"max_time_sec":c.seconds,"max_size_mb":2048}))?;
        Ok(())
    }
    fn dir(&self, tab: usize) -> Res<PathBuf> {
        let base = self.root.join(&self.name);
        for folder in TABS {
            fs::create_dir_all(base.join(folder)).map_err(err)?
        }
        Ok(base.join(TABS[tab]))
    }
    unsafe fn output(&self, id: &str, settings: Value) -> Res<P> {
        let b = &self.api;
        let k = cs(id);
        let d = self.data(settings)?;
        let p = (b.obs_output_create)(k.as_ptr(), k.as_ptr(), d, nil());
        (b.obs_data_release)(d);
        check(p, id)?;
        (b.obs_output_set_video_encoder)(p, self.v);
        (b.obs_output_set_audio_encoder)(p, self.a, 0);
        if id == "replay_buffer" {
            (b.signal_handler_connect)(
                (b.obs_output_get_signal_handler)(p),
                c"saved".as_ptr(),
                saved,
                nil(),
            )
        }
        if !(b.obs_output_start)(p) {
            let msg = (b.obs_output_get_last_error)(p);
            let reason = if msg.is_null() {
                "Check encoder and output settings".into()
            } else {
                CStr::from_ptr(msg).to_string_lossy().into_owned()
            };
            (b.obs_output_release)(p);
            return Err(format!("{id}: {reason}"));
        }
        Ok(p)
    }
    pub fn running(&self) -> bool {
        !self.replay.is_null() && unsafe { (self.api.obs_output_active)(self.replay) }
    }
    pub fn ready(&self) -> bool {
        self.running() && unsafe { (self.api.obs_source_get_width)(self.source) > 0 }
    }
    pub fn recording(&self) -> bool {
        !self.full.is_null() && unsafe { (self.api.obs_output_active)(self.full) }
    }
    pub fn saved(&self) -> bool {
        SAVED.swap(false, Ordering::AcqRel)
    }
    pub fn save(&self) -> Res<String> {
        unsafe {
            if !self.ready() {
                return Err("Waiting for game video".into());
            }
            let mut args = [0usize; 4];
            if !(self.api.proc_handler_call)(
                (self.api.obs_output_get_proc_handler)(self.replay),
                c"save".as_ptr(),
                args.as_mut_ptr().cast(),
            ) {
                return Err("Save request failed".into());
            }
            Ok("Saving replay…".into())
        }
    }
    pub fn session(&mut self) -> Res<String> {
        unsafe {
            if !self.full.is_null() {
                self.end(self.full);
                self.full = nil();
                return Ok("Session stopped".into());
            }
            if !self.ready() {
                return Err("Waiting for game video".into());
            }
            let p = self.dir(2)?.join(format!("Session-{}.{}", stamp(), self.recording_format));
            self.full = self.output("ffmpeg_muxer", json!({"path":p}))?;
            Ok("Recording full session".into())
        }
    }
    pub fn shot(&self) -> Res<String> {
        unsafe {
            if !self.ready() {
                return Err("Waiting for game video".into());
            }
            let [w, h] = self.canvas;
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            let state = Shot {
                width: w,
                height: h,
                tx,
                taken: AtomicBool::new(false),
            };
            let ptr = std::ptr::addr_of!(state) as P;
            (self.api.obs_add_raw_video_callback)([6, w, h, 2, 2].as_ptr(), frame, ptr);
            let result = rx.recv_timeout(Duration::from_secs(2));
            (self.api.obs_remove_raw_video_callback)(frame, ptr);
            let bytes = result.map_err(err)?;
            let p = self.dir(3)?.join(format!("Screenshot-{}.png", stamp()));
            image::save_buffer(&p, &bytes, w, h, image::ColorType::Rgba8).map_err(err)?;
            Ok("Screenshot saved".into())
        }
    }
    unsafe fn end(&self, p: P) {
        if p.is_null() {
            return;
        }
        let b = &self.api;
        if (b.obs_output_active)(p) {
            (b.obs_output_stop)(p);
            for _ in 0..150 {
                if !(b.obs_output_active)(p) {
                    break;
                }
                thread::sleep(Duration::from_millis(20))
            }
            if (b.obs_output_active)(p) {
                (b.obs_output_force_stop)(p)
            }
        }
        (b.obs_output_release)(p)
    }
    pub fn stop(&mut self) {
        unsafe {
            if !self.initialized {
                return;
            }
            self.end(self.full);
            self.end(self.replay);
            self.full = nil();
            self.replay = nil();
            let b = &self.api;
            (b.obs_set_output_source)(0, nil());
            (b.obs_set_output_source)(1, nil());
            for p in [self.v, self.a] {
                if !p.is_null() {
                    (b.obs_encoder_release)(p)
                }
            }
            if !self.scene.is_null() {
                (b.obs_scene_release)(self.scene)
            }
            for p in [self.source, self.audio] {
                if !p.is_null() {
                    (b.obs_source_release)(p)
                }
            }
            self.scene = nil();
            self.source = nil();
            self.audio = nil();
            self.v = nil();
            self.a = nil();
            self.name.clear()
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        if self.initialized {
            self.stop();
            unsafe { (self.api.obs_shutdown)() }
        }
    }
}
