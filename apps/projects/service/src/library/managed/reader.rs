use prism3d_contracts::storage::objects_v1::{ByteStream, Content, Operation, StorageError};
use sha2::{Digest, Sha256};

const CHUNK: usize = 16 * 1024;

/// Owns the Storage reader lease. Callers must drain to verified EOF before
/// using a staged transfer. A failed read poisons the stream.
pub(in crate::library) struct VerifiedReader {
    stream: Box<dyn ByteStream>,
    expected: Content,
    state: State,
}

enum State {
    Reading { remaining: u64, hash: Sha256 },
    Complete,
    Failed(StorageError),
}

impl VerifiedReader {
    pub(in crate::library) fn new(stream: Box<dyn ByteStream>, expected: Content) -> Self {
        Self {
            stream,
            expected,
            state: State::Reading {
                remaining: expected.bytes,
                hash: Sha256::new(),
            },
        }
    }

    pub(in crate::library) async fn read_verified(
        &mut self,
        buffer: &mut [u8],
    ) -> Result<usize, StorageError> {
        if buffer.is_empty() {
            return Err(StorageError::InvalidRange);
        }
        let result = self.advance(buffer).await;
        if let Err(error) = result {
            self.state = State::Failed(error);
        }
        result
    }

    async fn advance(&mut self, buffer: &mut [u8]) -> Result<usize, StorageError> {
        let (remaining, hash) = match &mut self.state {
            State::Reading { remaining, hash } => (remaining, hash),
            State::Complete => return Ok(0),
            State::Failed(error) => return Err(*error),
        };
        if *remaining == 0 {
            let digest: [u8; 32] = hash.clone().finalize().into();
            if digest != self.expected.sha256 || self.stream.read(&mut [0]).await? != 0 {
                return Err(StorageError::Unverified);
            }
            self.state = State::Complete;
            return Ok(0);
        }
        let limit = usize::try_from(*remaining)
            .unwrap_or(CHUNK)
            .min(CHUNK)
            .min(buffer.len());
        let target = &mut buffer[..limit];
        let count = self.stream.read(target).await?;
        let bytes = target.get(..count).ok_or(StorageError::Unverified)?;
        if bytes.is_empty() {
            return Err(StorageError::Unverified);
        }
        hash.update(bytes);
        *remaining -= count as u64;
        Ok(count)
    }
}

impl ByteStream for VerifiedReader {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(self.read_verified(buffer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(&'static [u8]);

    impl ByteStream for Fixture {
        fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
            Box::pin(async move {
                let (bytes, left) = self.0.split_at(self.0.len().min(buffer.len()));
                buffer[..bytes.len()].copy_from_slice(bytes);
                self.0 = left;
                Ok(bytes.len())
            })
        }
    }

    const HELLO: Content = Content {
        bytes: 5,
        sha256: [
            0x2c, 0xf2, 0x4d, 0xba, 0x5f, 0xb0, 0xa3, 0x0e, 0x26, 0xe8, 0x3b, 0x2a, 0xc5, 0xb9,
            0xe2, 0x9e, 0x1b, 0x16, 0x1e, 0x5c, 0x1f, 0xa7, 0x42, 0x5e, 0x73, 0x04, 0x33, 0x62,
            0x93, 0x8b, 0x98, 0x24,
        ],
    };

    #[tokio::test]
    async fn verifies_eof_after_the_exact_original() {
        let mut reader = VerifiedReader::new(Box::new(Fixture(b"hello")), HELLO);
        let mut bytes = [0; 5];
        assert_eq!(reader.read(&mut bytes[..2]).await, Ok(2));
        assert_eq!(reader.read(&mut bytes[2..]).await, Ok(3));
        assert_eq!(&bytes, b"hello");
        assert_eq!(reader.read(&mut bytes).await, Ok(0));
        assert_eq!(reader.read(&mut bytes).await, Ok(0));
    }

    #[tokio::test]
    async fn truncated_changed_and_extended_originals_never_reach_verified_eof() {
        for contents in [&b"hell"[..], &b"hellO"[..], &b"hello!"[..]] {
            let mut reader = VerifiedReader::new(Box::new(Fixture(contents)), HELLO);
            let mut buffer = [0; 16];
            assert_eq!(reader.read(&mut buffer).await, Ok(contents.len().min(5)));
            assert_eq!(
                reader.read(&mut buffer).await,
                Err(StorageError::Unverified)
            );
            assert_eq!(
                reader.read(&mut buffer).await,
                Err(StorageError::Unverified)
            );
        }
    }
}
