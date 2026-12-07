use std::cell::{Cell, UnsafeCell};
use std::ops::{Deref, DerefMut, Range};
use std::slice;

use serde::{Deserialize, Serialize};

/// Reference index to a register.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Register(pub usize);

pub struct RegisterData {
    data:          Vec<UnsafeCell<f32>>,
    num_coords:    usize,
    num_registers: usize,
    /// Length = `num_registers`.
    /// `borrowed[i]` acts as if the `RefCell` borrow flag for
    /// the `data` region for the `i`th register.
    borrowed:      Vec<Cell<BorrowFlag>>,
}

impl RegisterData {
    pub fn new(num_registers: usize) -> Self {
        Self {
            data: Vec::new(),
            num_coords: 0,
            num_registers,
            borrowed: vec![Cell::new(BorrowFlag::None); num_registers],
        }
    }

    pub fn set_num_coords(&mut self, num_coords: usize) {
        self.num_coords = num_coords;
        self.data
            .resize_with(self.num_coords.strict_mul(self.num_registers), || UnsafeCell::new(0.0));
    }

    pub fn set_num_registers(&mut self, num_registers: usize) {
        self.num_registers = num_registers;
        self.borrowed.resize(num_registers, Cell::new(BorrowFlag::None));
        self.data.resize_with(self.num_coords * self.num_registers, || UnsafeCell::new(0.0));
    }

    fn register_data_start(&self, register: Register) -> usize { self.num_coords * register.0 }

    pub fn borrow(&self, register: Register) -> Slice<'_> {
        self.try_borrow(register).expect("conflicts should have been checked during validation")
    }

    pub fn try_borrow(&self, register: Register) -> Result<Slice<'_>, BorrowError> {
        let borrow_flag = self
            .borrowed
            .get(register.0)
            .ok_or(BorrowError::OutOfBounds { register, num_registers: self.num_registers })?;
        let readers = match borrow_flag.get() {
            BorrowFlag::None => 0,
            BorrowFlag::Read(n) => n,
            BorrowFlag::Write => {
                return Err(BorrowError::AlreadyBorrowedForWrite { register });
            }
        };
        borrow_flag.set(BorrowFlag::Read(readers.checked_add(1).expect("too many borrows")));
        let offset = self.register_data_start(register);
        let ptr: *const UnsafeCell<f32> = unsafe {
            // SAFETY: `self.data` must have length `self.num_coords * self.num_registers`,
            // and `register.0 < self.num_registers` as checked by `borrowed.get(register.0)`.
            self.data.as_ptr().add(offset)
        };
        let ptr: *const f32 = ptr.cast();
        let slice: &[f32] = unsafe {
            // SAFETY: `ptr` is a valid start of a register region within the allocated object.
            // `self.num_coords` is the length of a register region.
            // The region is read-safe since `flag` is not `BorrowFlag::Write`.
            slice::from_raw_parts(ptr, self.num_coords)
        };
        Ok(Slice { slice, borrow_flag })
    }

    pub fn borrow_mut(&self, register: Register) -> SliceMut<'_> {
        self.try_borrow_mut(register).expect("conflicts should have been checked during validation")
    }

    pub fn try_borrow_mut(&self, register: Register) -> Result<SliceMut<'_>, BorrowError> {
        let borrow_flag = self
            .borrowed
            .get(register.0)
            .ok_or(BorrowError::OutOfBounds { register, num_registers: self.num_registers })?;
        match borrow_flag.get() {
            BorrowFlag::None => {}
            current @ (BorrowFlag::Read(_) | BorrowFlag::Write) => {
                return Err(BorrowError::AlreadyBorrowed { register, current });
            }
        }
        borrow_flag.set(BorrowFlag::Write);
        let offset = self.register_data_start(register);
        let ptr: *mut UnsafeCell<f32> = unsafe {
            // SAFETY: `self.data` must have length `self.num_coords * self.num_registers`,
            // and `register.0 < self.num_registers` as checked by `borrowed.get(register.0)`.
            self.data.as_ptr().add(offset).cast_mut()
        };
        let ptr: *mut f32 = ptr.cast();
        let slice: &mut [f32] = unsafe {
            // SAFETY: `ptr` is a valid start of a register region within the allocated object.
            // `self.num_coords` is the length of a register region.
            // The region is write-safe since `flag` is `BorrowFlag::None`.
            slice::from_raw_parts_mut(ptr, self.num_coords)
        };
        Ok(SliceMut { slice, borrow_flag })
    }

    pub fn get_mut(&mut self, register: Register) -> Option<&mut [f32]> {
        let start = self.register_data_start(register);
        let cell_slice = self.data.get_mut(start..(start + self.num_coords))?;
        Some(unsafe {
            // SAFETY: transmuting &mut UnsafeCell<f32> to &mut f32 is safe because
            // this is effectively calling `UnsafeCell::get_mut`
            // and relying on the transparent repr of `UnsafeCell<T>` as `T`.
            slice::from_raw_parts_mut(cell_slice.as_mut_ptr().cast::<f32>(), cell_slice.len())
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorrowFlag {
    None,
    Read(usize),
    Write,
}

#[derive(Debug)]
pub enum BorrowError {
    OutOfBounds { register: Register, num_registers: usize },
    AlreadyBorrowedForWrite { register: Register },
    AlreadyBorrowed { register: Register, current: BorrowFlag },
}

pub struct Slice<'a> {
    slice:       &'a [f32],
    borrow_flag: &'a Cell<BorrowFlag>,
}

impl Deref for Slice<'_> {
    type Target = [f32];

    fn deref(&self) -> &Self::Target { self.slice }
}

impl Drop for Slice<'_> {
    fn drop(&mut self) {
        let BorrowFlag::Read(n) = self.borrow_flag.get() else {
            panic!("possible double Ref drop")
        };
        self.borrow_flag.set(if n > 1 { BorrowFlag::Read(n - 1) } else { BorrowFlag::None });
    }
}

pub struct SliceMut<'a> {
    slice:       &'a mut [f32],
    borrow_flag: &'a Cell<BorrowFlag>,
}

impl Deref for SliceMut<'_> {
    type Target = [f32];

    fn deref(&self) -> &Self::Target { self.slice }
}

impl DerefMut for SliceMut<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target { self.slice }
}

impl Drop for SliceMut<'_> {
    fn drop(&mut self) {
        let BorrowFlag::Write = self.borrow_flag.get() else {
            panic!("possible double RefMut drop")
        };
        self.borrow_flag.set(BorrowFlag::None);
    }
}
