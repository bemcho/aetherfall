//! Transform one GLB header on the way into Bevy, without copying its binary
//! payload. Leave all other assets and metadata to the normal file reader.
use std::{
    path::{Path, PathBuf},
    pin::Pin,
    task::{Context, Poll},
};

use bevy::{
    asset::io::{
        AssetReader, AssetReaderError, AssetSourceBuilder, PathStream, Reader,
        ReaderNotSeekableError, SeekableReader, VecReader, file::FileAssetReader,
    },
    tasks::futures_lite::io::{AsyncRead, AsyncReadExt},
};

pub(super) fn source(dir: PathBuf, file: &'static str, edit: fn(&mut [u8])) -> AssetSourceBuilder {
    AssetSourceBuilder::new(move || {
        Box::new(ModelFiles {
            files: FileAssetReader::new(&dir),
            file,
            edit,
        })
    })
}

struct ModelFiles {
    files: FileAssetReader,
    file: &'static str,
    edit: fn(&mut [u8]),
}

impl AssetReader for ModelFiles {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let file = self.files.read(path).await?;
        let reader: Box<dyn Reader + 'a> = if path == Path::new(self.file) {
            Box::new(with_header(file, self.edit).await?)
        } else {
            Box::new(file)
        };
        Ok(reader)
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.files.read_meta(path).await
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        self.files.read_directory(path).await
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        self.files.is_directory(path).await
    }
}

/// Keep only the header and JSON in scratch memory. The loader reads the
/// binary payload straight from the original reader.
pub(super) async fn with_header(
    mut file: impl Reader,
    edit: fn(&mut [u8]),
) -> std::io::Result<impl Reader> {
    let mut prefix = Vec::new();
    (&mut file).take(20).read_to_end(&mut prefix).await?;
    if prefix.len() == 20 && &prefix[..8] == b"glTF\x02\0\0\0" && &prefix[16..] == b"JSON" {
        let len = u32::from_le_bytes(prefix[12..16].try_into().unwrap()) as usize;
        if len <= 1024 * 1024 {
            (&mut file)
                .take(len as u64)
                .read_to_end(&mut prefix)
                .await?;
            if let Some(json) = prefix.get_mut(20..20 + len) {
                edit(json);
            }
        }
    }
    Ok(Prefixed(VecReader::new(prefix).chain(file)))
}

struct Prefixed<R>(R);

impl<R: AsyncRead + Unpin> AsyncRead for Prefixed<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}

impl<R: AsyncRead + Unpin + Send + Sync> Reader for Prefixed<R> {
    fn seekable(&mut self) -> Result<&mut dyn SeekableReader, ReaderNotSeekableError> {
        Err(ReaderNotSeekableError)
    }
}
