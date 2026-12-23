//! Worker-local FileTree view. Keep std directory iteration for game discovery
//! and the engine's save serializer. Immutable assets use ranged host reads.
use shinki_emu_abi as abi;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

struct Tree {
    api: abi::FileTreeV1,
    sizes: BTreeMap<PathBuf, u64>,
}
thread_local! {static TREE:RefCell<Option<Tree>>=const {RefCell::new(None)};}
pub(crate) struct Mount;
fn bad() -> io::Error {
    io::Error::other("invalid ADV32 file service or entry")
}
fn check(code: abi::Status) -> io::Result<()> {
    if code == abi::OK {
        Ok(())
    } else {
        Err(io::Error::other(format!("file service status {code}")))
    }
}
fn relative(path: &Path) -> io::Result<&str> {
    path.strip_prefix("/game")
        .ok()
        .and_then(Path::to_str)
        .ok_or_else(bad)
}
fn saved(path: &str) -> bool {
    path.get(..17)
        .is_some_and(|p| p.eq_ignore_ascii_case("AdvData/SAVEDATA/"))
}

impl Mount {
    pub(crate) fn open(api: abi::FileTreeV1) -> io::Result<Self> {
        if TREE.with(|t| t.borrow().is_some()) {
            return Err(bad());
        }
        let root = Path::new("/game");
        fs::create_dir(root)?;
        let mount = Self;
        let mut tree = Tree {
            api,
            sizes: BTreeMap::new(),
        };
        let mut dirs = vec![root.to_owned()];
        let mut entries = 0;
        let mut save_bytes = 0u64;
        let mut name = [0u8; 4096];
        while let Some(dir) = dirs.pop() {
            let parent = abi::Bytes::new(relative(&dir)?.as_bytes());
            for i in 0..=100000 {
                let (mut n, mut size, mut kind) = (0, 0, 0);
                let status = unsafe {
                    api.entry.ok_or_else(bad)?(
                        api.context,
                        parent,
                        i,
                        name.as_mut_ptr(),
                        name.len(),
                        &mut n,
                        &mut size,
                        &mut kind,
                    )
                };
                if status == abi::NO_MATCH {
                    break;
                }
                check(status)?;
                entries += 1;
                let part =
                    std::str::from_utf8(name.get(..n).ok_or_else(bad)?).map_err(|_| bad())?;
                if entries > 100000
                    || matches!(part, "" | "." | "..")
                    || part.contains(['/', '\\', '\0', ':'])
                {
                    return Err(bad());
                }
                let path = dir.join(part);
                let id = relative(&path)?;
                if id.len() > 4096 || path.components().count() > 64 {
                    return Err(bad());
                }
                match kind {
                    2 => {
                        fs::create_dir(&path)?;
                        dirs.push(path);
                    }
                    1 => {
                        let mut out = fs::File::create_new(&path)?;
                        if saved(id) {
                            save_bytes = save_bytes.checked_add(size).ok_or_else(bad)?;
                            if size > 64 << 20 || save_bytes > 128 << 20 {
                                return Err(bad());
                            }
                            let mut input = Asset {
                                api,
                                path: path.clone(),
                                length: size,
                                pos: 0,
                            };
                            io::copy(&mut input, &mut out)?;
                        } else {
                            tree.sizes.insert(path, size);
                        }
                    }
                    _ => return Err(bad()),
                }
            }
        }
        TREE.with(|t| t.replace(Some(tree)));
        Ok(mount)
    }
}
impl Drop for Mount {
    fn drop(&mut self) {
        TREE.with(|t| t.replace(None));
        // Only our private MEMFS directory, created exclusively at open.
        let _ = fs::remove_dir_all("/game");
    }
}

pub(crate) struct Asset {
    api: abi::FileTreeV1,
    path: PathBuf,
    length: u64,
    pos: u64,
}
impl Asset {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        TREE.with(|t| {
            let t = t.borrow();
            let t = t.as_ref().ok_or_else(bad)?;
            Ok(Self {
                api: t.api,
                path: path.to_owned(),
                length: *t.sizes.get(path).ok_or_else(bad)?,
                pos: 0,
            })
        })
    }
    pub(crate) fn len(&self) -> u64 {
        self.length
    }
}
impl Read for Asset {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let count = self
            .length
            .saturating_sub(self.pos)
            .min(out.len() as u64)
            .min(1 << 20) as usize;
        if count == 0 {
            return Ok(0);
        }
        let mut n = 0;
        check(unsafe {
            self.api.read_at.ok_or_else(bad)?(
                self.api.context,
                abi::Bytes::new(relative(&self.path)?.as_bytes()),
                self.pos,
                out.as_mut_ptr(),
                count,
                &mut n,
            )
        })?;
        if n == 0 || n > count {
            return Err(bad());
        }
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for Asset {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.pos = match from {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(p) => self.length.checked_add_signed(p),
            SeekFrom::Current(p) => self.pos.checked_add_signed(p),
        }
        .ok_or_else(bad)?;
        Ok(self.pos)
    }
}
pub(crate) fn read(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    if saved(relative(path)?) {
        let file = fs::File::open(path)?;
        if file.metadata()?.len() > max as u64 {
            return Err(bad());
        }
        return fs::read(path);
    }
    let mut src = Asset::open(path)?;
    if src.length > max as u64 {
        return Err(bad());
    }
    let mut data = vec![0; src.length as usize];
    src.read_exact(&mut data)?;
    Ok(data)
}
pub(crate) fn commit(path: &Path) -> io::Result<()> {
    let id = relative(path)?;
    if !saved(id) {
        return Err(bad());
    }
    let bytes = read(path, 64 << 20)?;
    TREE.with(|t| {
        let api = t.borrow().as_ref().ok_or_else(bad)?.api;
        check(unsafe {
            api.write.ok_or_else(bad)?(
                api.context,
                abi::Bytes::new(id.as_bytes()),
                abi::Bytes::new(&bytes),
            )
        })?;
        check(unsafe { api.flush.ok_or_else(bad)?(api.context) })
    })
}

// One mixer and one writer per session. Host progress is cumulative across
// movie changes. A receipt belongs to its original track, never its successor.
#[cfg(not(feature = "video"))]
pub(crate) type Receipt = ();
#[cfg(feature = "video")]
pub(crate) type Receipt = (std::sync::Weak<crate::movie::MovieAudio>, u64);
pub(crate) struct Output {
    api: Option<abi::AudioOutputV1>,
    pending: std::collections::VecDeque<(u64, Receipt)>,
    played: u64,
    stalled: Option<std::time::Instant>,
}
impl Output {
    pub(crate) fn new(api: Option<abi::AudioOutputV1>) -> Self {
        Self {
            api,
            pending: Default::default(),
            played: 0,
            stalled: None,
        }
    }
    pub(crate) fn resumed(&mut self) {
        self.stalled = None
    }
    pub(crate) fn pump(&mut self, vm: &mut crate::vm::Vm) -> crate::Result<()> {
        let Some(api) = self.api else { return Ok(()) };
        let mut state = abi::AudioProgressV1::default();
        check(unsafe { api.progress.unwrap()(api.context, &mut state) })?;
        if state.played_frames < self.played || state.played_frames > state.accepted_frames {
            return Err(bad().into());
        }
        if self.played != state.played_frames {
            self.stalled = None;
            self.played = state.played_frames
        }
        while self
            .pending
            .front()
            .is_some_and(|(end, _)| *end <= self.played)
        {
            let (_, mark) = self.pending.pop_front().unwrap();
            #[cfg(not(feature = "video"))]
            let _ = mark;
            #[cfg(feature = "video")]
            let (weak, pos) = mark;
            #[cfg(feature = "video")]
            if let Some(track) = weak.upgrade() {
                track.accepted(pos)
            }
        }
        let queued = state.accepted_frames - self.played;
        if queued != 0
            && self
                .stalled
                .get_or_insert_with(std::time::Instant::now)
                .elapsed()
                > std::time::Duration::from_secs(3)
        {
            return Err(crate::Error::Audio(
                "Worker playback receipts stopped".into(),
            ));
        }
        // This high water mark is well below the SDK ring's 16384 frames.
        // accepted - played bounds both buffered and in-flight samples.
        let mut remaining = 8192u64.saturating_sub(queued);
        let mut samples = [0.0f32; 1024];
        while remaining > 0 {
            let frames = remaining.min(512) as usize;
            let receipt = vm.render_pcm(&mut samples[..frames * 2])?;
            check(unsafe { api.write.unwrap()(api.context, samples.as_ptr(), frames) })?;
            state.accepted_frames += frames as u64;
            if let Some(mark) = receipt {
                self.pending.push_back((state.accepted_frames, mark))
            }
            remaining -= frames as u64;
        }
        check(unsafe { api.flush.unwrap()(api.context) })?;
        Ok(())
    }
}
