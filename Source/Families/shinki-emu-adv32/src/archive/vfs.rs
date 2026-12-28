//! Read-only game resources and indexed archives for the ADV32 browser.
//! Loose files are exposed under the engine's lowercase logical resource keys;
//! CRM, PCK and VOICE.DAT archives keep their archive member paths as well.
use super::{Archive, ArchiveSource, Span};
use crate::crx::Crx;
use shinki_emu_sdk::vfs::{self, Entry, Format, ReadCache, ReadOnlyVfs};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{self, ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const MAX_RESOURCE_BYTES: usize = 64 * 1024 * 1024;
const RESOURCE_KINDS: &[&str] = &["mes", "grp", "music", "se", "movie", "voice"];

impl super::ArchiveSource for vfs::FileTreeReader {
    type Reader = Self;
    fn open_reader(&self) -> crate::Result<(Self, u64)> {
        Ok((self.clone(), self.len()))
    }
}

enum Backing {
    Path(Archive<PathBuf>),
    Tree(Archive<vfs::FileTreeReader>),
}

impl Backing {
    fn slots(&self) -> Vec<(String, Span)> {
        match self {
            Self::Path(archive) => archive_slots(archive),
            Self::Tree(archive) => archive_slots(archive),
        }
    }

    fn read_span(&self, span: Span, max: usize) -> crate::Result<Vec<u8>> {
        match self {
            Self::Path(archive) => archive.read(span, max),
            Self::Tree(archive) => archive.read(span, max),
        }
    }

    fn decode_image(&self, bytes: &[u8]) -> crate::Result<Crx> {
        match self {
            Self::Path(archive) => crate::graphics::decode_archive_image(archive, bytes, 0),
            Self::Tree(archive) => crate::graphics::decode_archive_image(archive, bytes, 0),
        }
    }
}

fn archive_slots<S: ArchiveSource>(archive: &Archive<S>) -> Vec<(String, Span)> {
    let mut slots: Vec<_> = archive
        .names
        .iter()
        .map(|(name, span)| (name.replace('\\', "/"), *span))
        .collect();
    // The animation directory can also contain unnamed frames.
    let named: HashSet<_> = archive
        .names
        .values()
        .map(|span| (span.offset, span.size))
        .collect();
    for (i, span) in archive.numbered.iter().enumerate() {
        if !named.contains(&(span.offset, span.size)) {
            slots.push((format!("frame-{i:05}"), *span));
        }
    }
    slots
}

enum LooseReader {
    File(File),
    Tree(vfs::FileTreeReader),
}

impl Read for LooseReader {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::File(file) => file.read(dst),
            Self::Tree(reader) => reader.read(dst),
        }
    }
}

impl Seek for LooseReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        match self {
            Self::File(file) => file.seek(from),
            Self::Tree(reader) => reader.seek(from),
        }
    }
}

enum LooseSource {
    Native(PathBuf),
    Tree(vfs::FileTreeVfs),
}

impl LooseSource {
    fn open(&self, path: &str) -> io::Result<LooseReader> {
        match self {
            Self::Native(root) => File::open(root.join(path)).map(LooseReader::File),
            Self::Tree(tree) => tree.open(path).map(LooseReader::Tree),
        }
    }

    fn open_archive(&self, path: &str) -> Option<Backing> {
        match self {
            Self::Native(root) => Archive::open(&root.join(path)).ok().map(Backing::Path),
            Self::Tree(tree) => {
                let reader = tree.open(path).ok()?;
                Archive::from_source(reader).ok().map(Backing::Tree)
            }
        }
    }
}

#[derive(Clone)]
enum Source {
    Archive {
        archive: usize,
        name: String,
        span: Span,
    },
    Loose {
        path: String,
        name: String,
    },
}

struct GameVfs {
    entries: Vec<Entry>,
    sources: Vec<Source>,
    archives: Vec<RefCell<Backing>>,
    loose: Option<LooseSource>,
    cache: ReadCache,
}

fn archive_candidate(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".crm")
        || lower.ends_with(".pck")
        || lower.rsplit('/').next() == Some("voice.dat")
}

fn formats(name: &str) -> Vec<Format> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".pcm") {
        vec![Format::Wav]
    } else if lower.ends_with(".crx") || !lower.contains('.') {
        vec![Format::Png]
    } else {
        vfs::formats_for(&lower)
    }
}

fn data_prefix(entries: &[Entry]) -> Option<String> {
    for entry in entries {
        let parts: Vec<&str> = entry.path.split('/').collect();
        for i in 0..parts.len() {
            if i + 2 < parts.len()
                && parts[i].eq_ignore_ascii_case("advdata")
                && parts[i + 1].eq_ignore_ascii_case("mes")
                && parts[i + 2].eq_ignore_ascii_case("start.mes")
            {
                return Some(parts[..=i].join("/"));
            }
        }
        if parts.len() >= 2
            && parts[0].eq_ignore_ascii_case("mes")
            && parts[1].eq_ignore_ascii_case("start.mes")
        {
            return Some(String::new());
        }
    }
    entries.iter().find_map(|entry| {
        let parts: Vec<&str> = entry.path.split('/').collect();
        parts
            .iter()
            .position(|part| part.eq_ignore_ascii_case("advdata"))
            .map(|index| parts[..=index].join("/"))
    })
}

fn loose_entries(entries: &[Entry], prefix: Option<&str>) -> Vec<(String, String, u64)> {
    let mut loose = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        if archive_candidate(&entry.path) {
            continue;
        }
        let rest = match prefix {
            Some(prefix) if !prefix.is_empty() => {
                let Some(rest) = entry.path.strip_prefix(prefix) else {
                    continue;
                };
                let Some(rest) = rest.strip_prefix('/') else {
                    continue;
                };
                rest
            }
            _ => entry.path.as_str(),
        };
        let mut parts = rest.split('/');
        let Some(kind) = parts.next() else {
            continue;
        };
        let Some(rest) = rest.split_once('/').map(|(_, rest)| rest) else {
            continue;
        };
        if !RESOURCE_KINDS
            .iter()
            .any(|candidate| kind.eq_ignore_ascii_case(candidate))
        {
            continue;
        }
        if rest.is_empty()
            || rest
                .split('/')
                .any(|part| part.is_empty() || part.starts_with('.'))
        {
            continue;
        }
        let path = format!(
            "logical/{}/{}",
            kind.to_ascii_lowercase(),
            rest.to_ascii_lowercase()
        );
        if !vfs::valid_path(&path) || !seen.insert(path.clone()) {
            continue;
        }
        loose.push((entry.path.clone(), path, entry.size));
    }
    loose
}

fn build_vfs(
    entries: Vec<Entry>,
    loose: Option<LooseSource>,
    archive_mounts: Vec<(String, Backing)>,
) -> io::Result<vfs::Vfs> {
    let mut files = Vec::new();
    let mut sources = Vec::new();
    let mut seen = HashSet::new();
    let mut archives = Vec::new();
    let mut logical = BTreeMap::new();
    let mut push =
        |path: String, size: u64, formats: Vec<Format>, source: Source| -> io::Result<()> {
            if !vfs::valid_path(&path) || files.len() >= vfs::abi::VFS_MAX_ENTRIES {
                return Err(ErrorKind::InvalidData.into());
            }
            if !seen.insert(path.clone()) {
                return Ok(());
            }
            files.push(Entry {
                id: files.len() as u64,
                path,
                size,
                formats,
            });
            sources.push(source);
            Ok(())
        };

    // Archive views remain available under archive/<relative-path>/<member>.
    for (label, backing) in archive_mounts {
        let archive_index = archives.len();
        let slots = backing.slots();
        archives.push(RefCell::new(backing));
        for (name, span) in slots {
            let formats = formats(&name);
            let source = Source::Archive {
                archive: archive_index,
                name: name.clone(),
                span,
            };
            push(
                format!("archive/{label}/{name}"),
                span.size,
                formats.clone(),
                source.clone(),
            )?;
            logical.insert(name, (span.size, formats, source));
        }
    }

    // Loose game files are visible through the engine's virtual resource keys.
    if let Some(prefix) = data_prefix(&entries) {
        for (path, name, size) in loose_entries(&entries, Some(&prefix)) {
            let formats = formats(&name);
            push(
                name.clone(),
                size,
                formats,
                Source::Loose {
                    path,
                    name: name.clone(),
                },
            )?;
        }
    }

    // Keep the historical logical alias for archive members; the last mount wins.
    for (name, (size, formats, source)) in logical {
        push(format!("logical/{name}"), size, formats, source)?;
    }

    if files.is_empty() {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(Box::new(GameVfs {
        entries: files,
        sources,
        archives,
        loose,
        cache: ReadCache::default(),
    }))
}

fn from_entries(entries: Vec<Entry>, loose: LooseSource) -> io::Result<vfs::Vfs> {
    let mut mounts = Vec::new();
    for entry in &entries {
        if archive_candidate(&entry.path) {
            if let Some(backing) = loose.open_archive(&entry.path) {
                mounts.push((entry.path.clone(), backing));
            }
        }
    }
    build_vfs(entries, Some(loose), mounts)
}

pub(crate) fn mount(path: &Path) -> io::Result<vfs::Vfs> {
    let metadata = path.symlink_metadata()?;
    if metadata.is_symlink() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    if metadata.is_file() {
        let archive = Archive::open(path).map_err(|_| ErrorKind::InvalidData)?;
        let label = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(ErrorKind::InvalidData)?
            .to_owned();
        return build_vfs(Vec::new(), None, vec![(label, Backing::Path(archive))]);
    }
    let root = path.canonicalize()?;
    let loose = LooseSource::Native(root);
    let dir = vfs::DirectoryVfs::new(match &loose {
        LooseSource::Native(root) => root,
        LooseSource::Tree(_) => unreachable!(),
    })?;
    let entries = dir.index()?.to_vec();
    from_entries(entries, loose)
}

pub(crate) fn mount_tree(tree: vfs::abi::FileTreeV1) -> io::Result<vfs::Vfs> {
    // SAFETY: VfsV1 keeps the borrowed host tree live until this mount closes.
    let tree = unsafe { vfs::FileTreeVfs::new(tree)? };
    let entries = tree.index()?.to_vec();
    from_entries(entries, LooseSource::Tree(tree))
}

fn decode_wav(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let sound = crate::audio::decode(bytes, &AtomicBool::new(false)).map_err(io::Error::other)?;
    if sound.frames.len() > 16 * 1024 * 1024 {
        return Err(ErrorKind::InvalidData.into());
    }
    let pcm: Vec<_> = sound
        .frames
        .iter()
        .flat_map(|f| [f.left, f.right])
        .map(|v| (v * 32768.0).round() as i16)
        .collect();
    vfs::wav(sound.sample_rate, 2, &pcm)
}

impl GameVfs {
    fn load_encoded(&self, row: usize, format: Format) -> io::Result<Vec<u8>> {
        let source = self.sources.get(row).ok_or(ErrorKind::NotFound)?;
        match source {
            Source::Archive {
                archive,
                name,
                span,
            } => {
                let bytes = self.archives[*archive]
                    .borrow()
                    .read_span(*span, MAX_RESOURCE_BYTES)
                    .map_err(io::Error::other)?;
                match format {
                    Format::Png if bytes.starts_with(b"CRX") => {
                        let image = self.archives[*archive]
                            .borrow()
                            .decode_image(&bytes)
                            .map_err(io::Error::other)?
                            .image;
                        vfs::png(image.width(), image.height(), image.as_raw())
                    }
                    Format::Wav if name.ends_with(".pcm") => decode_wav(&bytes),
                    _ => vfs::convert(format, &bytes),
                }
            }
            Source::Loose { path, name } => {
                let size = self.entries[row].size;
                if size > MAX_RESOURCE_BYTES as u64 {
                    return Err(ErrorKind::InvalidData.into());
                }
                let mut bytes = vec![0; size as usize];
                self.loose
                    .as_ref()
                    .ok_or(ErrorKind::NotFound)?
                    .open(path)?
                    .read_exact(&mut bytes)?;
                match format {
                    Format::Png if name.ends_with(".crx") => {
                        let image = Crx::decode(&bytes).map_err(io::Error::other)?;
                        vfs::png(
                            image.image.width(),
                            image.image.height(),
                            image.image.as_raw(),
                        )
                    }
                    Format::Wav if name.ends_with(".pcm") => decode_wav(&bytes),
                    _ => vfs::convert(format, &bytes),
                }
            }
        }
    }
}

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

fn checked_read(count: usize, dst: &[u8]) -> io::Result<usize> {
    if count == 0 && !dst.is_empty() {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(count)
}

impl ReadOnlyVfs for GameVfs {
    fn entries(&self) -> io::Result<Vec<Entry>> {
        Ok(self.entries.clone())
    }

    fn index(&self) -> io::Result<std::borrow::Cow<'_, [Entry]>> {
        Ok(std::borrow::Cow::Borrowed(&self.entries))
    }

    fn read(&self, id: u64, format: Format, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        let row = usize::try_from(id).map_err(|_| ErrorKind::InvalidInput)?;
        let entry = self.entries.get(row).ok_or(ErrorKind::NotFound)?;
        if format != Format::Raw && !entry.formats.contains(&format) {
            return Err(ErrorKind::Unsupported.into());
        }
        if format == Format::Raw {
            if offset >= entry.size {
                return Ok(0);
            }
            let want = entry.size.saturating_sub(offset).min(dst.len() as u64) as usize;
            if want == 0 {
                return Ok(0);
            }
            let source = self.sources.get(row).ok_or(ErrorKind::NotFound)?;
            return match source {
                Source::Archive { archive, span, .. } => {
                    let range = Span {
                        offset: span.offset + offset,
                        size: want as u64,
                    };
                    let bytes = self.archives[*archive]
                        .borrow()
                        .read_span(range, want)
                        .map_err(io::Error::other)?;
                    if bytes.len() != want {
                        return Err(invalid());
                    }
                    dst[..want].copy_from_slice(&bytes);
                    Ok(want)
                }
                Source::Loose { path, .. } => {
                    let mut reader = self.loose.as_ref().ok_or(ErrorKind::NotFound)?.open(path)?;
                    reader.seek(SeekFrom::Start(offset))?;
                    let mut read = 0;
                    while read < want {
                        let count = reader.read(&mut dst[read..want])?;
                        if count == 0 {
                            break;
                        }
                        read += count;
                    }
                    checked_read(read, &dst[..want])
                }
            };
        }
        self.cache
            .read(id, format, offset, dst, || self.load_encoded(row, format))
    }
}

#[test]
fn archive_vfs_reads_ranges_and_converts_without_runtime() {
    let dir = std::env::temp_dir().join(format!(
        "{}-vfs-{}",
        env!("CARGO_PKG_NAME"),
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut payload = b"CRXG".to_vec();
    for word in [0u16, 0, 1, 2, 1, 0, 0, 0] {
        payload.extend(word.to_le_bytes());
    }
    payload.extend([255, 1, 2, 3, 4, 1, 2, 3, 4]);
    let mut pack = 1u32.to_le_bytes().to_vec();
    pack.extend(12u32.to_le_bytes());
    pack.extend((payload.len() as u32).to_le_bytes());
    pack.extend(&payload);
    let file = dir.join("frames.pck");
    let expected = &b"\x89PNG\r\n\x1a\n"[..];
    let format = Format::Png;

    std::fs::write(&file, &pack).unwrap();
    for source in [&dir, &file] {
        static TABLE: vfs::abi::VfsV1 = shinki_emu_sdk::vfs_table!(mount, mount_tree);
        // SAFETY: the table remains live throughout the fixture session.
        let mounted = unsafe { vfs::Browser::open(TABLE, source) }.unwrap();
        let entries = mounted.entries().unwrap();
        assert_eq!(entries.len(), 2);
        for entry in entries {
            assert!(entry.formats.contains(&format));
            assert_eq!(entry.size, payload.len() as u64);
            let mut data = [0; 16];
            assert_eq!(
                mounted
                    .read(entry.id, Format::Raw, entry.size - 3, &mut data)
                    .unwrap(),
                3
            );
            assert_eq!(&data[..3], &payload[payload.len() - 3..]);
            assert_eq!(
                mounted
                    .read(entry.id, Format::Raw, entry.size, &mut data)
                    .unwrap(),
                0
            );
            let n = mounted.read(entry.id, format, 0, &mut data).unwrap();
            assert!(n >= expected.len());
            assert_eq!(&data[..expected.len()], expected);
            mounted.read(entry.id, format, 1, &mut data[..2]).unwrap();
            assert_eq!(&data[..2], &expected[1..3]);
        }
    }
    assert_eq!(std::fs::read(&file).unwrap(), pack);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn loose_mes_and_crx_are_visible_next_to_archives() {
    let dir = std::env::temp_dir().join(format!(
        "{}-loose-{}",
        env!("CARGO_PKG_NAME"),
        std::process::id()
    ));
    let mes = dir.join("AdvData/MES");
    let grp = dir.join("AdvData/GRP");
    std::fs::create_dir_all(&mes).unwrap();
    std::fs::create_dir_all(&grp).unwrap();
    std::fs::write(mes.join("start.mes"), b"fixture mes").unwrap();
    let mut crx = b"CRXG".to_vec();
    for word in [0u16, 0, 1, 2, 1, 0, 0, 0] {
        crx.extend(word.to_le_bytes());
    }
    crx.extend([255, 1, 2, 3, 4, 1, 2, 3, 4]);
    std::fs::write(grp.join("sample.CRX"), &crx).unwrap();
    static TABLE: vfs::abi::VfsV1 = shinki_emu_sdk::vfs_table!(mount, mount_tree);
    // SAFETY: the table remains live throughout the fixture session.
    let mounted = unsafe { vfs::Browser::open(TABLE, &dir) }.unwrap();
    let entries = mounted.entries().unwrap();
    let mes_entry = entries
        .iter()
        .find(|entry| entry.path == "logical/mes/start.mes")
        .unwrap();
    let mut data = [0; 11];
    assert_eq!(
        mounted
            .read(mes_entry.id, Format::Raw, 0, &mut data)
            .unwrap(),
        11
    );
    assert_eq!(&data, b"fixture mes");
    let crx_entry = entries
        .iter()
        .find(|entry| entry.path == "logical/grp/sample.crx")
        .unwrap();
    assert!(crx_entry.formats.contains(&Format::Png));
    let mut png = [0; 8];
    mounted
        .read(crx_entry.id, Format::Png, 0, &mut png)
        .unwrap();
    assert_eq!(&png, b"\x89PNG\r\n\x1a\n");
    std::fs::remove_dir_all(dir).unwrap();
}
