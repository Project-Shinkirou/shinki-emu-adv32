use super::{Archive, Span};
use shinki_emu_sdk::vfs::{self, Entry, Format, ReadCache, ReadOnlyVfs};
use std::{
    io::{self, ErrorKind, Result},
    path::Path,
    sync::atomic::AtomicBool,
};

impl super::ArchiveSource for vfs::FileTreeReader {
    type Reader = Self;
    fn open_reader(&self) -> crate::Result<(Self, u64)> {
        Ok((self.clone(), self.len()))
    }
}

struct Browse<S> {
    archive: Archive<S>,
    slots: Vec<(String, Span)>,
    cache: ReadCache,
}

const EXTENSIONS: &[&str] = &["crm", "pck", "dat"];

fn validate(path: &Path) -> Result<()> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dat"))
        && !path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("voice.dat"))
    {
        return Err(ErrorKind::Unsupported.into());
    }
    Ok(())
}

pub(crate) fn mount(path: &Path) -> Result<vfs::Vfs> {
    vfs::mount_archives_recursive(path, EXTENSIONS, 5, |path| {
        validate(path)?;
        browse(Archive::open(path).map_err(|_| ErrorKind::InvalidData)?)
    })
}

pub(crate) fn mount_tree(tree: vfs::abi::FileTreeV1) -> Result<vfs::Vfs> {
    // SAFETY: VfsV1 keeps the borrowed host tree live until this mount closes.
    let tree = unsafe { vfs::FileTreeVfs::new(tree)? };
    tree.mount_archives_recursive(EXTENSIONS, 5, |path, reader| {
        validate(path)?;
        browse(Archive::from_source(reader).map_err(|_| ErrorKind::InvalidData)?)
    })
}

fn browse<S: super::ArchiveSource + 'static>(archive: Archive<S>) -> Result<vfs::Vfs> {
    let mut slots: Vec<_> = archive
        .names
        .iter()
        .map(|(name, span)| (name.replace('\\', "/"), *span))
        .collect();
    // The animation directory can also contain unnamed frames.
    let named: std::collections::BTreeSet<_> =
        archive.names.values().map(|s| (s.offset, s.size)).collect();
    for (i, span) in archive.numbered.iter().enumerate() {
        if !named.contains(&(span.offset, span.size)) {
            slots.push((format!("frame-{i:05}"), *span));
        }
    }
    Ok(Box::new(Browse {
        archive,
        slots,
        cache: ReadCache::default(),
    }))
}

fn formats(name: &str) -> Vec<Format> {
    if name.ends_with(".pcm") {
        vec![Format::Wav]
    } else if name.ends_with(".crx") || !name.contains('.') {
        vec![Format::Png]
    } else {
        vfs::formats_for(name)
    }
}

impl<S: super::ArchiveSource> ReadOnlyVfs for Browse<S> {
    fn entries(&self) -> Result<Vec<Entry>> {
        Ok(self
            .slots
            .iter()
            .enumerate()
            .map(|(index, (name, span))| Entry {
                id: index as u64 + 1,
                path: name.clone(),
                size: span.size,
                formats: formats(name),
            })
            .collect())
    }

    fn read(&self, id: u64, format: Format, offset: u64, dst: &mut [u8]) -> Result<usize> {
        let index = usize::try_from(id)
            .ok()
            .and_then(|v| v.checked_sub(1))
            .ok_or(ErrorKind::InvalidInput)?;
        let (name, span) = self.slots.get(index).ok_or(ErrorKind::NotFound)?;
        if format == Format::Raw {
            let size = span.size.saturating_sub(offset).min(dst.len() as u64);
            if size == 0 {
                return Ok(0);
            }
            let range = Span {
                offset: span.offset + offset,
                size,
            };
            let bytes = self
                .archive
                .read(range, dst.len())
                .map_err(io::Error::other)?;
            dst[..bytes.len()].copy_from_slice(&bytes);
            return Ok(bytes.len());
        }
        self.cache.read(id, format, offset, dst, || {
            let bytes = self
                .archive
                .read(*span, 64 * 1024 * 1024)
                .map_err(io::Error::other)?;
            match format {
                Format::Png if bytes.starts_with(b"CRX") => {
                    let image = crate::graphics::decode_archive_image(&self.archive, &bytes, 0)
                        .map_err(io::Error::other)?
                        .image;
                    vfs::png(image.width(), image.height(), image.as_raw())
                }
                Format::Wav if name.ends_with(".pcm") => {
                    let sound = crate::audio::decode(&bytes, &AtomicBool::new(false))
                        .map_err(io::Error::other)?;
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
                _ => vfs::convert(format, &bytes),
            }
        })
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
