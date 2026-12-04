// SPDX-License-Identifier: GPL-3.0-or-later
//! The PBDF container used by most POD data files, plus the binary [`Reader`] / [`Writer`]
//! shared by every format parser.
//!
//! A PBDF file is a sequence
//! of equally sized blocks. Each block carries XOR-encrypted payload dwords followed by a
//! checksum dword. The decrypted payload starts with the file size, an offset table and the
//! format-specific data.
//!
//! ```
//! use open_pod_pbdf::{PbdfBuilder, PbdfFile, PbdfKey, BlockSize};
//!
//! let bytes = PbdfBuilder::new(PbdfKey(0x0F2E), BlockSize::new(0x200).unwrap())
//!     .section(b"hello".to_vec())
//!     .build();
//! let file = PbdfFile::decrypt(&bytes).unwrap();
//! assert_eq!(&file.section(0).unwrap().bytes(5).unwrap(), b"hello");
//! ```

mod builder;
mod cipher;
mod container;
mod error;
mod reader;
mod text;
mod writer;

pub use builder::PbdfBuilder;
pub use cipher::{BlockSize, PbdfKey};
pub use container::PbdfFile;
pub use error::{PbdfError, ReadError};
pub use reader::Reader;
pub use text::{c_string, put_c_string};
pub use writer::Writer;
