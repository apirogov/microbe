//! Never yields and never ends. Proves that a wall-clock or fuel budget can stop a guest that
//! does not cooperate -- the case a host-side timeout alone cannot handle.

fn main() {
    let mut acc: u64 = 0;
    let mut i: u64 = 0;
    loop {
        i = i.wrapping_add(1);
        acc = acc.wrapping_add(i).rotate_left(7) ^ i;
        // Read it back through a volatile so the optimizer cannot delete the loop.
        unsafe { std::ptr::read_volatile(&acc) };
    }
}
