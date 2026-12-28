use crate::{Error, game::Game, vm::Vm};
use roukaku_media_core::{Extent2D, OwnedPixelBuffer};
use shinki_emu_abi as abi;
#[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
use shinki_emu_sdk::gpu_scene::GpuSceneHost;
#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_arch = "wasm32",
    target_env = "ohos"
))]
use shinki_emu_sdk::runtime::WindowCommand;
use shinki_emu_sdk::{
    StageCanvas,
    native::{NativeFailure, ServiceContext, config_entries, lease_cpu, window_request},
    runtime::{ConfigValue, RuntimeEvent},
};
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    time::Instant,
};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    thread::{self, JoinHandle},
    time::Duration,
};

const FORMAT: abi::Bytes = abi::Bytes::from_static(b"adv32.mes");
const FORMATS: &[abi::Bytes] = &[FORMAT];
#[cfg(not(target_arch = "wasm32"))]
const RENDER: abi::RenderExtentSupport = abi::RenderExtentSupport {
    min: abi::Extent {
        width: 320,
        height: 180,
    },
    // At most 64 MiB per tightly packed RGBA8 frame, including letterboxing.
    max: abi::Extent {
        width: 4096,
        height: 4096,
    },
    default: abi::Extent {
        width: 0,
        height: 0,
    },
    flags: abi::RENDER_PRESERVE_ASPECT,
    reserved: 0,
};
#[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
const HARDWARE_COMPOSITING: &str = "hardware_compositing";
#[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
const HEADLESS_AUDIO_DEVICE: &str = "headless_audio_device";
#[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
const NULL_AUDIO_DEVICE: &str = "nullaudiodevice";
#[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
const AUDIO_DEVICES: &[abi::Bytes] = &[
    abi::Bytes::from_static(b"native"),
    abi::Bytes::from_static(NULL_AUDIO_DEVICE.as_bytes()),
];
#[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
const AUDIO_DEVICE_LABELS: &[abi::Bytes] = &[
    abi::Bytes::from_static(b"Native audio"),
    abi::Bytes::from_static(b"Clocked null audio (test only)"),
];
const FONT_FILE: &str = "font_file";
const SKIP_DISC_CHECK: &str = "skip_disc_check";
#[cfg(not(target_arch = "wasm32"))]
const DISC_CONFIGURATION: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(SKIP_DISC_CHECK.as_bytes()),
    label: abi::Bytes::from_static(b"Skip startup disc check"),
    group: abi::Bytes::from_static(b"Startup"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_BOOL,
        reserved: 0,
        integer: 0,
        number: 0.0,
        text: abi::Bytes::EMPTY,
    },
    integer_min: 0,
    integer_max: 0,
    number_min: 0.0,
    number_max: 0.0,
    max_bytes: 0,
    flags: abi::CONFIG_FLAG_ADVANCED,
    choices: ptr::null(),
    choice_count: 0,
    description: abi::Bytes::from_static(
        b"Start ADV32 from installed data without performing native startup media authorization.",
    ),
    choice_labels: ptr::null(),
    step: 0.0,
    unit: abi::Bytes::EMPTY,
};
#[cfg(not(target_arch = "wasm32"))]
const FONT_CONFIGURATION: abi::ConfigField = abi::ConfigField {
    id: abi::Bytes::from_static(FONT_FILE.as_bytes()),
    label: abi::Bytes::from_static(b"Font file"),
    group: abi::Bytes::from_static(b"Text"),
    default_value: abi::ConfigValue {
        kind: abi::VALUE_STRING,
        reserved: 0,
        integer: 0,
        number: 0.0,
        text: abi::Bytes::EMPTY,
    },
    integer_min: 0,
    integer_max: 0,
    number_min: 0.0,
    number_max: 0.0,
    max_bytes: 1024,
    flags: abi::CONFIG_FLAG_FILE_PATH | abi::CONFIG_FLAG_GAME_RELATIVE,
    choices: ptr::null(),
    choice_count: 0,
    description: abi::Bytes::from_static(b"Use a font file from the game directory."),
    choice_labels: ptr::null(),
    step: 0.0,
    unit: abi::Bytes::EMPTY,
};
#[cfg(target_arch = "wasm32")]
const CONFIGURATION: &[abi::ConfigField] = &[];
#[cfg(target_env = "ohos")]
const CONFIGURATION: &[abi::ConfigField] = &[FONT_CONFIGURATION, DISC_CONFIGURATION];
#[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
const CONFIGURATION: &[abi::ConfigField] = &[
    FONT_CONFIGURATION,
    DISC_CONFIGURATION,
    abi::ConfigField {
        id: abi::Bytes::from_static(HARDWARE_COMPOSITING.as_bytes()),
        label: abi::Bytes::from_static(b"Hardware compositing"),
        group: abi::Bytes::from_static(b"Video"),
        default_value: abi::ConfigValue {
            kind: abi::VALUE_BOOL,
            reserved: 0,
            integer: 1,
            number: 0.0,
            text: abi::Bytes::EMPTY,
        },
        integer_min: 0,
        integer_max: 0,
        number_min: 0.0,
        number_max: 0.0,
        max_bytes: 0,
        flags: 0,
        choices: ptr::null(),
        choice_count: 0,
        description: abi::Bytes::from_static(b"Use a hardware GPU to composite supported scenes."),
        choice_labels: ptr::null(),
        step: 0.0,
        unit: abi::Bytes::EMPTY,
    },
    abi::ConfigField {
        id: abi::Bytes::from_static(HEADLESS_AUDIO_DEVICE.as_bytes()),
        label: abi::Bytes::from_static(b"Headless audio device"),
        group: abi::Bytes::from_static(b"Diagnostics"),
        default_value: abi::ConfigValue {
            kind: abi::VALUE_ENUM,
            reserved: 0,
            integer: 0,
            number: 0.0,
            text: AUDIO_DEVICES[0],
        },
        integer_min: 0,
        integer_max: 0,
        number_min: 0.0,
        number_max: 0.0,
        max_bytes: 0,
        flags: abi::CONFIG_FLAG_ADVANCED,
        choices: AUDIO_DEVICES.as_ptr(),
        choice_count: AUDIO_DEVICES.len(),
        description: abi::Bytes::from_static(b"Use a clocked PCM sink for explicit audio tests."),
        choice_labels: AUDIO_DEVICE_LABELS.as_ptr(),
        step: 0.0,
        unit: abi::Bytes::EMPTY,
    },
];
static PROBE_ID: Mutex<String> = Mutex::new(String::new());
static API: abi::CoreApi = abi::CoreApi {
    header: abi::Header::of::<abi::CoreApi>(),
    layout: abi::CORE_LAYOUT,
    describe: Some(describe),
    open: Some(open),
    input: Some(input),
    state: Some(state),
    cancel: Some(cancel),
    close: Some(close),
    extension: Some(shinki_emu_sdk::vfs_extension!(
        crate::archive::vfs::mount,
        extension,
        crate::archive::vfs::mount_tree
    )),
};

type Result<T> = std::result::Result<T, NativeFailure>;

struct SessionOptions {
    #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
    gpu_host: Option<GpuSceneHost>,
    #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
    null_audio: bool,
    skip_disc_check: bool,
    font_file: Option<PathBuf>,
    #[cfg(feature = "video")]
    cache_directory: Option<Arc<Path>>,
    #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
    render_extent: abi::Extent,
}

/// Query used by the statically linked Manager.
///
/// # Safety
/// A non-null output pointer must be writable for one pointer.
pub unsafe extern "C" fn adv32_query(
    version: u32,
    output: *mut *const abi::CoreApi,
) -> abi::Status {
    if output.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null()) };
    if version != abi::ABI_VERSION {
        return abi::UNSUPPORTED;
    }
    unsafe { output.write(&API) };
    abi::OK
}

#[cfg(feature = "dynamic-plugin-export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shinki_emu_query(
    version: u32,
    output: *mut *const abi::CoreApi,
) -> abi::Status {
    unsafe { adv32_query(version, output) }
}

fn descriptor() -> abi::Descriptor {
    abi::Descriptor {
        header: abi::Header::of::<abi::Descriptor>(),
        family_id: abi::Bytes::from_static(b"adv32"),
        plugin_id: abi::Bytes::from_static(b"shinki.emu.adv32"),
        version: abi::Bytes::from_static(
            option_env!("SHINKI_EMU_PRODUCT_VERSION")
                .unwrap_or(env!("CARGO_PKG_VERSION"))
                .as_bytes(),
        ),
        #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
        behavior: Some(shinki_emu_abi::behaviors!(
            abi::CAP_CPU_SURFACE => 1,
            abi::CAP_RENDER_EXTENT => 1,
            abi::GPU_SCENE_SERVICE => 1,
            abi::ASSET_UPSCALE_SERVICE => 1,
        )),
        #[cfg(target_env = "ohos")]
        behavior: Some(
            shinki_emu_abi::behaviors!(abi::CAP_CPU_SURFACE => 1, abi::CAP_RENDER_EXTENT => 1),
        ),
        #[cfg(target_arch = "wasm32")]
        behavior: Some(shinki_emu_abi::behaviors!(abi::CAP_CPU_SURFACE => 1)),
        formats: FORMATS.as_ptr(),
        format_count: FORMATS.len(),
        configuration: CONFIGURATION.as_ptr(),
        configuration_count: CONFIGURATION.len(),
        display_name: abi::Bytes::from_static(b"Shinki ADV32"),
        family_name: abi::Bytes::from_static(b"ADV32"),
        #[cfg(not(target_arch = "wasm32"))]
        render: RENDER,
        #[cfg(target_arch = "wasm32")]
        render: Default::default(),
    }
}

fn invalid(status: abi::Status) -> NativeFailure {
    NativeFailure::new(
        status,
        "SHINKI_EMU_ADV32_ABI",
        "invalid ADV32 ABI request or state",
    )
}

fn runtime(cause: Error) -> NativeFailure {
    NativeFailure::new(
        abi::CORE_ERROR,
        "SHINKI_EMU_ADV32_RUNTIME",
        cause.to_string(),
    )
}

fn boundary(error: *mut abi::Error, action: impl FnOnce() -> Result<()>) -> abi::Status {
    let result =
        catch_unwind(AssertUnwindSafe(action)).unwrap_or_else(|_| Err(invalid(abi::PANICKED)));
    match result {
        Ok(()) => abi::OK,
        Err(cause) => {
            if let Some(error) = unsafe { error.as_mut() } {
                *error = cause.diagnostic();
            }
            cause.status
        }
    }
}

unsafe extern "C" fn initialize(
    diagnostics: *const abi::Diagnostics,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let diagnostics =
            unsafe { diagnostics.as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        if !diagnostics.header.accepts::<abi::Diagnostics>() || diagnostics.emit.is_none() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        unsafe { abi::diagnostic_bridge::install(*diagnostics) }.map_err(invalid)
    })
}

unsafe extern "C" fn describe(output: *mut abi::Descriptor, error: *mut abi::Error) -> abi::Status {
    boundary(error, || {
        let output = unsafe { output.as_mut() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        *output = descriptor();
        Ok(())
    })
}

unsafe extern "C" fn probe(
    path: abi::Bytes,
    output: *mut abi::ProbeResult,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let output = unsafe { output.as_mut() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        let path = Path::new(unsafe { path.text(32768) }.map_err(invalid)?);
        let game = Game::find(path)
            .map_err(runtime)?
            .ok_or_else(|| invalid(abi::NO_MATCH))?;
        let mut id = PROBE_ID.lock().map_err(|_| invalid(abi::PANICKED))?;
        *id = game.id;
        *output = abi::ProbeResult {
            game_id: abi::Bytes::new(id.as_bytes()),
            format: FORMAT,
            confidence_permyriad: 10000,
            reserved: 0,
        };
        Ok(())
    })
}

struct Frame {
    pixels: OwnedPixelBuffer,
    generation: u64,
    timestamp_ns: u64,
}

struct Shared {
    services: Arc<ServiceContext>,
    surface: abi::SurfaceInfo,
    canvas: StageCanvas,
    frame: Mutex<Frame>,
    state: Mutex<abi::SessionState>,
    leases: Arc<AtomicUsize>,
}

#[cfg(not(target_arch = "wasm32"))]
type Batch = Arc<Mutex<Option<Vec<RuntimeEvent>>>>;

// Pack adjacent input into the same bounded ABI-sized batch while the VM
// is busy painting. Taking the batch seals it before the worker runs it.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct InputTail(Mutex<Option<Batch>>);

#[cfg(not(target_arch = "wasm32"))]
impl InputTail {
    fn send(
        &self,
        queue: &SyncSender<Command>,
        command: Command,
    ) -> std::result::Result<(), TrySendError<Command>> {
        let mut tail = self.0.lock().unwrap();
        match command {
            Command::Input(events)
                if !events
                    .iter()
                    .any(|e| matches!(e, RuntimeEvent::WindowSuspended { .. })) =>
            {
                if let Some(batch) = tail.as_ref()
                    && let Some(pending) = batch.lock().unwrap().as_mut()
                    && pending.len() + events.len() <= 256
                {
                    pending.extend(events);
                    return Ok(());
                }
                let batch = Arc::new(Mutex::new(Some(events)));
                queue.try_send(Command::Batch(batch.clone()))?;
                *tail = Some(batch);
                Ok(())
            }
            barrier => {
                queue.try_send(barrier)?;
                *tail = None;
                Ok(())
            }
        }
    }
}

enum Command {
    #[cfg(not(target_arch = "wasm32"))]
    Batch(Batch),
    Input(Vec<RuntimeEvent>),
    #[cfg(not(target_arch = "wasm32"))]
    Pause(bool),
}

struct Handle {
    shared: Arc<Shared>,
    queue: SyncSender<Command>,
    #[cfg(not(target_arch = "wasm32"))]
    tail: InputTail,
    #[cfg(target_arch = "wasm32")]
    execution: std::cell::RefCell<Execution>,
    #[cfg(target_arch = "wasm32")]
    sound: std::cell::RefCell<crate::portable::Output>,
    #[cfg(target_arch = "wasm32")]
    _mount: crate::portable::Mount,
    #[cfg(not(target_arch = "wasm32"))]
    thread: JoinHandle<Result<()>>,
}

unsafe fn handle<'a>(session: abi::Session) -> Result<&'a Handle> {
    unsafe { session.cast::<Handle>().as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))
}

unsafe extern "C" fn open(
    raw_request: *const abi::OpenRequest,
    output: *mut abi::OpenResult,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let output = unsafe { output.as_mut() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        output.session = ptr::null_mut();
        let request =
            unsafe { raw_request.as_ref() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        if !request.header.accepts::<abi::OpenRequest>()
            || !request.host.header.accepts::<abi::HostServices>()
            || request.session_epoch == 0
            || request.host.cancellation.is_cancelled.is_none()
            || request.window.suspended > 1
        {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        let descriptor = descriptor();
        descriptor
            .render
            .validate_request(
                unsafe { descriptor.supports(abi::CAP_RENDER_EXTENT, 1) }.map_err(invalid)?,
                request.render_extent,
            )
            .map_err(invalid)?;
        let config = unsafe { config_entries(descriptor, request) }.map_err(invalid)?;
        #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
        let hardware_compositing = config
            .iter()
            .find_map(|entry| match entry.value {
                ConfigValue::Bool(value) if entry.id == HARDWARE_COMPOSITING => Some(value),
                _ => None,
            })
            .unwrap_or(true);
        #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
        let gpu_host = if hardware_compositing {
            unsafe { GpuSceneHost::from_request(raw_request) }.map_err(invalid)?
        } else {
            None
        };
        #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
        let null_audio = config.iter().any(|entry| {
            entry.id == HEADLESS_AUDIO_DEVICE
                && matches!(&entry.value, ConfigValue::Enum(device) if device == NULL_AUDIO_DEVICE)
        });
        #[cfg(all(target_os = "android", feature = "dynamic-plugin-export"))]
        if !null_audio {
            shinki_emu_sdk::android_audio::require_context()?;
        }
        let skip_disc_check = config.iter().any(|entry| {
            entry.id == SKIP_DISC_CHECK && matches!(entry.value, ConfigValue::Bool(true))
        });
        let font_file = config.iter().find_map(|entry| match &entry.value {
            ConfigValue::String(value) if entry.id == FONT_FILE && !value.is_empty() => {
                Some(PathBuf::from(value))
            }
            _ => None,
        });
        let options = SessionOptions {
            #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
            gpu_host,
            #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
            null_audio,
            skip_disc_check,
            font_file,
            #[cfg(feature = "video")]
            cache_directory: unsafe { shinki_emu_sdk::native::host_cache_directory(raw_request) }
                .map_err(invalid)?,
            #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
            render_extent: request.render_extent,
        };
        let path = PathBuf::from(unsafe { request.game_path.text(32768) }.map_err(invalid)?);
        let services = Arc::new(ServiceContext {
            session: request.session_epoch,
            epoch: AtomicU64::new(1),
            cancelled: AtomicBool::new(false),
            waiting: AtomicBool::new(false),
            text: None,
            window: request.host.window.request.map(|_| request.host.window),
            host_cancel: Some(request.host.cancellation),
        });
        if services.is_cancelled() {
            return Err(invalid(abi::CANCELLED));
        }
        let suspended = request.window.suspended != 0;
        let (queue, commands) = sync_channel(64);
        #[cfg(not(target_arch = "wasm32"))]
        let (shared, thread) = {
            let (ready, startup) = sync_channel(1);
            let thread = thread::Builder::new()
                .name("adv32-native".into())
                .spawn(move || {
                    let worker_services = Arc::clone(&services);
                    let mut result = catch_unwind(AssertUnwindSafe(|| {
                        serve(&path, suspended, options, worker_services, commands, &ready)
                    }))
                    .unwrap_or_else(|_| Err(invalid(abi::PANICKED)));
                    if let Err(cause) = &result {
                        let _ = ready.try_send(Err(cause.clone()));
                    }
                    services.invalidate();
                    if services.cancelled.load(Ordering::Acquire)
                        && result
                            .as_ref()
                            .is_err_and(|cause| cause.status == abi::CANCELLED)
                    {
                        result = Ok(());
                    }
                    result
                })
                .map_err(|_| invalid(abi::CORE_ERROR))?;
            let shared = match startup.recv() {
                Ok(Ok(shared)) => shared,
                result => {
                    let _ = thread.join();
                    return Err(result
                        .ok()
                        .and_then(std::result::Result::err)
                        .unwrap_or_else(|| invalid(abi::CORE_ERROR)));
                }
            };
            (shared, thread)
        };
        #[cfg(target_arch = "wasm32")]
        let files = unsafe { abi::FileTreeV1::from_request(raw_request) }
            .map_err(invalid)?
            .ok_or_else(|| invalid(abi::UNSUPPORTED))?;
        #[cfg(target_arch = "wasm32")]
        let mount = crate::portable::Mount::open(files).map_err(|e| runtime(e.into()))?;
        #[cfg(target_arch = "wasm32")]
        let sound = std::cell::RefCell::new(crate::portable::Output::new(
            unsafe { abi::AudioOutputV1::from_request(raw_request) }.map_err(invalid)?,
        ));
        #[cfg(target_arch = "wasm32")]
        let (shared, execution) = {
            let (shared, exec) = prepare(&path, suspended, options, services, commands)?;
            (shared, std::cell::RefCell::new(exec))
        };
        *output = abi::OpenResult {
            surface: shared.surface,
            session: Box::into_raw(Box::new(Handle {
                shared,
                queue,
                #[cfg(not(target_arch = "wasm32"))]
                tail: InputTail::default(),
                #[cfg(not(target_arch = "wasm32"))]
                thread,
                #[cfg(target_arch = "wasm32")]
                execution,
                #[cfg(target_arch = "wasm32")]
                sound,
                #[cfg(target_arch = "wasm32")]
                _mount: mount,
            }))
            .cast(),
            context_epoch: 1,
            output_epoch: 1,
        };
        Ok(())
    })
}

fn prepare(
    path: &Path,
    suspended: bool,
    options: SessionOptions,
    services: Arc<ServiceContext>,
    #[cfg(target_arch = "wasm32")] commands: Receiver<Command>,
) -> Result<(Arc<Shared>, Execution)> {
    let game = Game::find(path)
        .map_err(runtime)?
        .ok_or_else(|| invalid(abi::NO_MATCH))?;
    let mut vm = Vm::new(game, options.font_file.as_deref()).map_err(runtime)?;
    #[cfg(feature = "video")]
    vm.set_movie_cache_directory(options.cache_directory);
    vm.set_skip_disc_check(options.skip_disc_check);
    #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
    vm.set_null_audio(options.null_audio);
    let (width, height) = vm.extent();
    let extent = abi::Extent { width, height };
    #[cfg(any(target_env = "ohos", target_arch = "wasm32"))]
    let raster = extent;
    #[cfg(not(any(target_env = "ohos", target_arch = "wasm32")))]
    let raster = if let Some(host) = options.gpu_host {
        let requested = if options.render_extent == abi::Extent::default() {
            extent
        } else {
            options.render_extent
        };
        let canvas = StageCanvas::new(
            Extent2D::new(extent.width, extent.height),
            Extent2D::new(requested.width, requested.height),
        )
        .map_err(|_| invalid(abi::INVALID_ARGUMENT))?;
        if vm
            .enable_hardware_compositor(canvas, Some(host))
            .map_err(runtime)?
        {
            requested
        } else {
            extent
        }
    } else {
        extent
    };
    let canvas = StageCanvas::new(
        Extent2D::new(extent.width, extent.height),
        Extent2D::new(raster.width, raster.height),
    )
    .map_err(|_| invalid(abi::INVALID_ARGUMENT))?;
    vm.set_presentation(canvas);
    let surface = abi::SurfaceInfo {
        kind: abi::SURFACE_CPU,
        pixel_format: abi::PIXEL_RGBA8,
        color: abi::COLOR_SRGB,
        alpha: abi::ALPHA_IGNORED,
        rows: abi::ROWS_TOP_DOWN,
        logical: extent,
        raster,
        stride: u64::from(raster.width) * 4,
    };
    surface.validate().map_err(invalid)?;
    let frame_bytes = surface.cpu_bytes().map_err(invalid)?;
    let shared = Arc::new(Shared {
        services,
        surface,
        canvas,
        frame: Mutex::new(Frame {
            pixels: OwnedPixelBuffer::from_vec(Vec::new()),
            generation: 0,
            timestamp_ns: 0,
        }),
        state: Mutex::new(abi::SessionState {
            state: if suspended {
                abi::SESSION_PAUSED
            } else {
                abi::SESSION_RUNNING
            },
            flags: 0,
            context_epoch: 1,
            output_epoch: 1,
            error: abi::Error::default(),
        }),
        leases: Arc::new(AtomicUsize::new(0)),
    });

    let started = Instant::now();
    Ok((
        shared,
        Execution {
            vm,
            suspended,
            paused: suspended,
            explicit_pause: false,
            started,
            previous: started,
            window_sequence: 0,
            #[cfg(target_arch = "wasm32")]
            commands,
            frame_bytes,
        },
    ))
}
struct Execution {
    vm: Vm,
    suspended: bool,
    paused: bool,
    explicit_pause: bool,
    started: Instant,
    previous: Instant,
    window_sequence: u64,
    frame_bytes: usize,
    #[cfg(target_arch = "wasm32")]
    commands: Receiver<Command>,
}
#[cfg(not(target_arch = "wasm32"))]
fn serve(
    path: &Path,
    suspended: bool,
    options: SessionOptions,
    services: Arc<ServiceContext>,
    commands: Receiver<Command>,
    ready: &SyncSender<Result<Arc<Shared>>>,
) -> Result<()> {
    let (shared, mut exec) = prepare(path, suspended, options, services)?;
    if ready.send(Ok(Arc::clone(&shared))).is_err() {
        return Ok(());
    }
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
        let mut pump =
            shinki_emu_sdk::native::pump::CommandPump::new(commands, Duration::from_millis(8));
        while let Some(tick) = pump.next_tick(|| shared.services.is_cancelled()) {
            exec.step(&shared, tick.command)?;
        }
        exec.vm.flush_pending_saves().map_err(runtime)
    }))
    .unwrap_or_else(|_| Err(invalid(abi::PANICKED)));
    if let Err(cause) = &result {
        let mut state = shared
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.state = abi::SESSION_FAILED;
        state.error = cause.diagnostic();
    }
    result
}

impl Execution {
    fn step(&mut self, shared: &Shared, command: Option<Command>) -> Result<()> {
        let mut events = Vec::new();
        match command {
            #[cfg(not(target_arch = "wasm32"))]
            Some(Command::Batch(batch)) => {
                events = batch.lock().unwrap().take().unwrap();
            }
            Some(Command::Input(input)) => {
                for event in &input {
                    if let RuntimeEvent::WindowSuspended { suspended } = event {
                        self.suspended = *suspended;
                    }
                }
                events = input;
            }
            #[cfg(not(target_arch = "wasm32"))]
            Some(Command::Pause(value)) => self.explicit_pause = value,
            None => {}
        }
        let next_paused = self.explicit_pause || self.suspended;
        if next_paused != self.paused {
            self.vm.set_paused(next_paused).map_err(runtime)?;
            self.paused = next_paused;
        }
        let now = Instant::now();
        if !self.paused
            && let Some(image) = self
                .vm
                .tick(now.saturating_duration_since(self.previous), &events)
                .map_err(runtime)?
        {
            if image.as_slice().len() != self.frame_bytes {
                return Err(runtime(Error::Invalid("ADV32 presentation frame size")));
            }
            let mut frame = shared.frame.lock().map_err(|_| invalid(abi::PANICKED))?;
            if image.as_slice() != frame.pixels.as_slice() {
                frame.pixels = image;
                frame.generation += 1;
                frame.timestamp_ns =
                    u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX);
            }
        }

        while let Some(window) = self.vm.window_command() {
            // Mobile hosts own one fixed game surface, not a movable client window.
            #[cfg(any(
                target_os = "android",
                target_os = "ios",
                target_arch = "wasm32",
                target_env = "ohos"
            ))]
            if matches!(
                window,
                WindowCommand::SetVisibility(_) | WindowCommand::SetClientSize { .. }
            ) {
                continue;
            }
            self.window_sequence += 1;
            window_request(&shared.services, self.window_sequence, &window)?;
        }
        self.previous = now;
        let mut state = shared.state.lock().map_err(|_| invalid(abi::PANICKED))?;
        state.state = if self.vm.finished() {
            abi::SESSION_FINISHED
        } else if self.paused {
            abi::SESSION_PAUSED
        } else {
            abi::SESSION_RUNNING
        };
        Ok(())
    }
}
#[cfg(target_arch = "wasm32")]
unsafe extern "C" fn advance(
    raw: abi::Session,
    _now: u64,
    frame: *mut abi::FrameIdentity,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { handle(raw) }?;
        let output = unsafe { frame.as_mut() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        let shared = &session.shared;
        if shared.services.is_cancelled() {
            return Err(invalid(abi::CANCELLED));
        }
        let mut exec = session
            .execution
            .try_borrow_mut()
            .map_err(|_| invalid(abi::INVALID_STATE))?;
        // Drain the bounded input queue in order, then advance the VM once.
        let mut events = Vec::new();
        for Command::Input(batch) in exec.commands.try_iter().take(64) {
            events.extend(batch);
        }
        let command = Some(Command::Input(events));
        exec.step(shared, command)?;
        if !exec.paused {
            session
                .sound
                .borrow_mut()
                .pump(&mut exec.vm)
                .map_err(runtime)?;
        }
        *output = abi::FrameIdentity {
            session_epoch: shared.services.session,
            output_epoch: 1,
            generation: shared
                .frame
                .lock()
                .map_err(|_| invalid(abi::PANICKED))?
                .generation,
        };
        Ok(())
    })
}
unsafe extern "C" fn input(
    session: abi::Session,
    events: *const abi::InputEvent,
    count: usize,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { handle(session) }?;
        let events = unsafe { abi::borrowed_array(events, count, 256) }.map_err(invalid)?;
        let events = unsafe {
            shinki_emu_sdk::native_input::translate(
                &session.shared.services,
                &session.shared.canvas,
                events,
            )
        }
        .map_err(invalid)?;
        #[cfg(not(target_arch = "wasm32"))]
        let sent = session.tail.send(&session.queue, Command::Input(events));
        #[cfg(target_arch = "wasm32")]
        let sent = session.queue.try_send(Command::Input(events));
        match sent {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err(invalid(abi::CAPACITY)),
            Err(TrySendError::Disconnected(_)) => {
                let state = session
                    .shared
                    .state
                    .lock()
                    .map_err(|_| invalid(abi::PANICKED))?;
                if state.state != abi::SESSION_FAILED {
                    return Err(invalid(abi::CORE_ERROR));
                }
                let code =
                    String::from_utf8_lossy(&state.error.code[..state.error.code_len as usize]);
                let message = String::from_utf8_lossy(
                    &state.error.message[..state.error.message_len as usize],
                );
                Err(NativeFailure::new(
                    abi::CORE_ERROR,
                    code.into_owned(),
                    message.into_owned(),
                ))
            }
        }
    })
}

unsafe extern "C" fn control(
    session: abi::Session,
    command: u32,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { handle(session) }?;
        let paused = match command {
            abi::CONTROL_PAUSE => true,
            abi::CONTROL_RESUME => false,
            _ => return Err(invalid(abi::UNSUPPORTED)),
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            session
                .tail
                .send(&session.queue, Command::Pause(paused))
                .map_err(|_| invalid(abi::CAPACITY))
        }
        #[cfg(target_arch = "wasm32")]
        {
            // The host stops pumping while paused. Apply this transition immediately.
            let mut exec = session
                .execution
                .try_borrow_mut()
                .map_err(|_| invalid(abi::INVALID_STATE))?;
            session.sound.borrow_mut().resumed();
            exec.explicit_pause = paused;
            let next = paused || exec.suspended;
            exec.vm.set_paused(next).map_err(runtime)?;
            exec.paused = next;
            exec.previous = Instant::now();
            session
                .shared
                .state
                .lock()
                .map_err(|_| invalid(abi::PANICKED))?
                .state = if next {
                abi::SESSION_PAUSED
            } else {
                abi::SESSION_RUNNING
            };
            Ok(())
        }
    })
}

unsafe extern "C" fn state(
    session: abi::Session,
    output: *mut abi::SessionState,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { handle(session) }?;
        let output = unsafe { output.as_mut() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        let mut state = *session
            .shared
            .state
            .lock()
            .map_err(|_| invalid(abi::PANICKED))?;
        state.context_epoch = session.shared.services.epoch.load(Ordering::Acquire);
        if session.shared.services.cancelled.load(Ordering::Acquire)
            && state.state != abi::SESSION_FAILED
        {
            state.state = abi::SESSION_FINISHED;
        }
        *output = state;
        Ok(())
    })
}

unsafe extern "C" fn frame(
    session: abi::Session,
    after: abi::FrameIdentity,
    output: *mut abi::FrameSurface,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let session = unsafe { handle(session) }?;
        let output = unsafe { output.as_mut() }.ok_or_else(|| invalid(abi::INVALID_ARGUMENT))?;
        let shared = &session.shared;
        let frame = shared.frame.lock().map_err(|_| invalid(abi::PANICKED))?;
        let identity = abi::FrameIdentity {
            session_epoch: shared.services.session,
            output_epoch: 1,
            generation: frame.generation,
        };
        *output = abi::FrameSurface::snapshot(
            after,
            identity,
            shared.surface,
            frame.timestamp_ns,
            || lease_cpu(&frame.pixels, &shared.leases, OwnedPixelBuffer::as_slice),
        );
        Ok(())
    })
}

unsafe extern "C" fn cancel(session: abi::Session) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(session) = unsafe { handle(session) } {
            session.shared.services.cancel();
        }
    }));
}

unsafe extern "C" fn close(session: abi::Session, error: *mut abi::Error) -> abi::Status {
    boundary(error, || {
        if session.is_null() {
            return Err(invalid(abi::INVALID_ARGUMENT));
        }
        let session = unsafe { Box::from_raw(session.cast::<Handle>()) };
        session.shared.services.cancel();
        #[cfg(not(target_arch = "wasm32"))]
        {
            session.thread.join().map_err(|_| invalid(abi::PANICKED))?
        }
        #[cfg(target_arch = "wasm32")]
        {
            let result = session
                .execution
                .into_inner()
                .vm
                .flush_pending_saves()
                .map_err(runtime);
            session.shared.services.invalidate();
            result
        }
    })
}

unsafe extern "C" fn extension(
    name: abi::Bytes,
    version: u32,
    output: *mut *const std::ffi::c_void,
) -> abi::Status {
    unsafe { abi::extensions_v1(resolve_v1, name, version, output) }
}

unsafe extern "C" fn resolve_v1(
    name: abi::Bytes,
    version: u32,
    output: *mut *const c_void,
) -> abi::Status {
    if output.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { output.write(ptr::null()) };
    let name = match unsafe { name.as_slice(128) } {
        Ok(name) => name,
        Err(status) => return status,
    };
    static STANDARD: abi::StandardExtensions =
        abi::standard_extensions!(Some(initialize), Some(probe), Some(control), Some(frame));
    if let Some(table) = STANDARD.resolve(name, version) {
        unsafe { output.write(table) };
        return abi::OK;
    }
    #[cfg(target_arch = "wasm32")]
    if name == abi::AUDIO_OUTPUT_EXTENSION && version == abi::AUDIO_OUTPUT_VERSION {
        unsafe { output.write(ptr::from_ref(&abi::AUDIO_OUTPUT_MARKER).cast()) };
        return abi::OK;
    }
    #[cfg(target_arch = "wasm32")]
    if name == abi::COOPERATIVE_PUMP_EXTENSION && version == 1 {
        static PUMP: abi::CooperativePumpV1 = abi::CooperativePumpV1 {
            header: abi::CooperativePumpV1::HEADER,
            advance: Some(advance),
        };
        unsafe { output.write(std::ptr::from_ref(&PUMP).cast()) };
        return abi::OK;
    }
    if name == abi::SESSION_PAUSE_EXTENSION && version == abi::SESSION_PAUSE_VERSION {
        unsafe extern "C" fn set_paused(
            session: abi::Session,
            paused: u32,
            error: *mut abi::Error,
        ) -> abi::Status {
            let command = match paused {
                0 => abi::CONTROL_RESUME,
                1 => abi::CONTROL_PAUSE,
                _ => return abi::INVALID_ARGUMENT,
            };
            unsafe { control(session, command, error) }
        }
        static PAUSE: abi::SessionPauseV1 = abi::SessionPauseV1 {
            header: abi::SessionPauseV1::HEADER,
            set_paused: Some(set_paused),
        };
        unsafe { output.write(std::ptr::from_ref(&PAUSE).cast()) };
        return abi::OK;
    }
    #[cfg(all(target_os = "android", feature = "dynamic-plugin-export"))]
    if name == abi::ANDROID_CONTEXT_EXTENSION && version == abi::ANDROID_CONTEXT_VERSION {
        unsafe { output.write(ptr::from_ref(&ANDROID_CONTEXT).cast()) };
        return abi::OK;
    }
    abi::UNSUPPORTED
}

#[cfg(all(target_os = "android", feature = "dynamic-plugin-export"))]
static ANDROID_CONTEXT: abi::AndroidContextV1 = abi::AndroidContextV1 {
    header: abi::Header::of::<abi::AndroidContextV1>(),
    initialize: Some(initialize_android_context),
};

#[cfg(all(target_os = "android", feature = "dynamic-plugin-export"))]
unsafe extern "C" fn initialize_android_context(
    java_vm: *mut c_void,
    application: *mut c_void,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || unsafe {
        shinki_emu_sdk::android_audio::bind_context(java_vm, application)
    })
}

#[test]
fn negotiated_v4_tables_are_versioned() {
    API.validate().unwrap();
    macro_rules! check {
        ($name:ident, $ty:ident, $field:ident) => {{
            let table = unsafe { API.table::<abi::$ty>(abi::$name, abi::$ty::HEADER) }
                .unwrap()
                .unwrap();
            assert!(table.$field.is_some());
            let mut wrong = abi::$ty::HEADER;
            wrong.version += 1;
            assert!(matches!(
                unsafe { API.table::<abi::$ty>(abi::$name, wrong) },
                Err(abi::INCOMPATIBLE)
            ));
            assert!(matches!(
                unsafe { API.table::<abi::$ty>(b"shinki.test.missing", abi::$ty::HEADER) },
                Ok(None)
            ));
        }};
    }
    check!(DIAGNOSTICS_EXTENSION, DiagnosticsSinkV1, initialize);
    check!(PROBE_EXTENSION, ProbeV1, probe);
    check!(SESSION_CONTROL_EXTENSION, SessionControlV1, control);
    check!(CPU_FRAME_EXTENSION, CpuFrameV1, frame);
    check!(SESSION_PAUSE_EXTENSION, SessionPauseV1, set_paused);
}

#[test]
fn descriptor_declares_asset_upscale_only_for_native_sprites() {
    let desc = descriptor();
    // SAFETY: the descriptor and callback are defined by this crate.
    assert_eq!(
        unsafe { desc.supports(abi::GPU_SCENE_SERVICE, 1) }.unwrap(),
        !cfg!(any(target_env = "ohos", target_arch = "wasm32"))
    );
    assert_eq!(
        unsafe { desc.supports(abi::ASSET_UPSCALE_SERVICE, 1) }.unwrap(),
        !cfg!(any(target_env = "ohos", target_arch = "wasm32"))
    );
}
#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn rapid_input_is_bounded_and_ordered_across_pause_and_consumption() {
    let (tx, rx) = sync_channel(64);
    let tail = InputTail::default();
    let send = |i: usize| {
        tail.send(
            &tx,
            Command::Input(vec![RuntimeEvent::PointerMove {
                x: i as f32,
                y: 0.0,
            }]),
        )
        .unwrap()
    };
    for i in 0..1200 {
        if i == 600 {
            tail.send(&tx, Command::Pause(true)).unwrap();
        }
        send(i);
    }
    let mut index = 0;
    for size in [256, 256, 88, 0, 256, 256, 88] {
        match rx.try_recv().unwrap() {
            Command::Pause(true) => assert_eq!((index, size), (600, 0)),
            Command::Batch(batch) => {
                let events = batch.lock().unwrap().take().unwrap();
                assert_eq!(events.len(), size);
                for event in events {
                    let RuntimeEvent::PointerMove { x, .. } = event else {
                        panic!()
                    };
                    assert_eq!(x as usize, index);
                    index += 1;
                }
            }
            _ => panic!(),
        }
    }
    assert_eq!(index, 1200);
    send(1200);
    assert!(matches!(rx.try_recv(), Ok(Command::Batch(_))));
}
