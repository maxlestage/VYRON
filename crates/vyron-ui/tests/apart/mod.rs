//! Runs a test of a program that starts them itself, as the ones of Rust are:
//! on a thread of its own, with 2 MiB of stack. The first thread of a program
//! has half of that on Windows, and the window moves whole from one function
//! to the next in a program that is not optimized.

pub fn run(test: fn()) -> std::thread::Result<()> {
    let thread = std::thread::Builder::new().stack_size(2 << 20);
    thread.spawn(test).expect("a thread starts").join()
}
