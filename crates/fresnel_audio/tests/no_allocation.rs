//! The mixer never allocates nor frees memory (ADR 0062): measured by counting what the mixing thread asks of
//! the allocator while it mixes every kind of voice and command.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use fresnel_assets::Asset;
use fresnel_audio::{Audio, Channels, Place, PlaySettings, Sound, SoundData, StreamedSound};
use fresnel_core::math::Vec3;

/// Counts the allocations and frees of the thread that turned counting on.
struct CountingAllocator;

thread_local! {
    static IS_COUNTING: Cell<bool> = const { Cell::new(false) };
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

fn count_call() {
    if IS_COUNTING.with(Cell::get) {
        CALLS.with(|calls| calls.set(calls.get() + 1));
    }
}

// SAFETY: every call is forwarded to the system allocator as it came; counting touches only thread-local cells
// of `const` initializers, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_call();
        // SAFETY: the caller's guarantees for `layout` are those of `System`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count_call();
        // SAFETY: `ptr` was allocated by `System` with `layout`, as the caller guarantees.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count_call();
        // SAFETY: as for `dealloc`, and `new_size` is valid as the caller guarantees.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// How many allocator calls `f` made on this thread.
fn allocator_calls(f: impl FnOnce()) -> usize {
    CALLS.with(|calls| calls.set(0));
    IS_COUNTING.with(|counting| counting.set(true));
    f();
    IS_COUNTING.with(|counting| counting.set(false));
    CALLS.with(Cell::get)
}

#[test]
fn mixing_never_allocates_nor_frees() {
    const RATE: u32 = 48_000;
    let (mut audio, mut output) = Audio::with_offline_output(RATE);
    let short = Sound::new(
        SoundData::new(vec![0.1; 480].into(), Channels::Mono, 44_100).expect("the sound is valid"),
    );
    let file = include_bytes!("data/tones.ogg");
    let music = StreamedSound::decode(file).expect("the test file is valid");
    let decoded = Sound::decode(file).expect("the test file is valid");
    let mut out = vec![[0.0; 2]; 1_024];

    // More voices than the limit, so that some are cut; voices that end; a stream; a voice placed on one side;
    // every command.
    audio.play_streamed(
        &music,
        &PlaySettings {
            is_looping: true,
            ..PlaySettings::new("Master")
        },
    );
    let looping = audio
        .play(
            &decoded,
            &PlaySettings {
                is_looping: true,
                pitch: 1.3,
                place: Place::At(Vec3::new(3.0, 1.0, 0.0)),
                ..PlaySettings::new("Master")
            },
        )
        .expect("the voice plays");
    for _ in 0..40 {
        audio.play(
            &short,
            &PlaySettings {
                fade_in_secs: 0.001,
                ..PlaySettings::new("Master")
            },
        );
    }
    audio.set_volume(looping, 0.5, 0.1);
    audio.set_pitch(looping, 0.7, 0.1);
    audio.set_bus_volume("Master", 0.8);
    output.decode_streams();

    let calls = allocator_calls(|| {
        for _ in 0..20 {
            output.render(&mut out);
        }
    });
    audio.stop(looping, 0.0);
    let stop_calls = allocator_calls(|| output.render(&mut out));
    audio.update();

    assert!(
        allocator_calls(|| drop(std::hint::black_box(vec![0_u8; 1]))) > 0,
        "the counter counts"
    );
    assert_eq!(calls, 0, "mixing called the allocator");
    assert_eq!(stop_calls, 0, "ending voices called the allocator");
    assert!(!audio.is_playing(looping));
}
