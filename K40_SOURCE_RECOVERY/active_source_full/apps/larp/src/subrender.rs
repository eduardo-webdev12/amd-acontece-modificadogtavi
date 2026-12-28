//! More recording threads than the title's build has: eight, or what
//! `LARP_SUBRENDER_WORKERS` asks (6 to 8; 5 leaves the title as it is).
//!
//! The title records its parallel render phases on five threads, a count
//! compiled into it: its per-thread data are static arrays of five (by the
//! index byte in the thread's TLS block) or six (by index + flag, the
//! render thread first), addressed from some four thousand instructions,
//! and a setter called off those threads changes all six elements with
//! code written out six times. What is done about each, before the title
//! runs (the arrays first, the count last):
//!
//! 1. Every such array is moved to memory near the image with room behind
//!    it, and every instruction that addresses it is aimed there
//!    (`larp_loader::move_data`, which finds them itself and refuses on
//!    a count the build's table does not give). The first elements stay as
//!    they are laid out, so the title's code for its own five is unchanged.
//! 2. An added thread gets an index byte the build never used
//!    (`larp_game::subrender`, `added`), so its elements lie in that
//!    room, and the title's indexed code serves it as written.
//! 3. The setters that change "all six" are detoured to a thunk that runs
//!    each again for every added element (`larp_loader`, `replay`), from
//!    the first start of the recording threads on.
//! 4. What the title counts or encodes by thread: the count itself, the
//!    index byte a thread is given, the waiter's tag in a task's budget
//!    word (the thread's number, so it stays in four bits), the ranks that
//!    have a page reservation, and the mask of slots its contexts take in
//!    the textures' state records (a byte: eight threads at most). A record
//!    has two pointers for each of five such slots; an added thread's are
//!    kept here, by the record's address (`track_cell`).
//! 5. Arrays inside objects (the particle manager's, the async queue's
//!    events, the render-phase objects' viewports): the object is made
//!    longer and the added elements lie behind its end, or the array is
//!    used at its end. Where the title builds or rewrites an array element
//!    by element, with code written out for five, the added elements are
//!    done right after its last (`larp_loader::call_after`): the same
//!    call, or a copy of the last element where the title makes them alike.
//!
//! Async compute is turned off by the title's own switch: each recording
//! thread would have a second context for it, and the title has twelve
//! track slots for all its contexts (the render thread's and five threads'
//! two each) and six timelines for those of async compute. With
//! `LARP_SUBRENDER_ASYNC=1` it stays on: the track slots become sixteen
//! (`AsyncShare::widen`), and the build's five contexts of async compute are
//! lent to the tasks (`record_task`), which begin and end one each, in the
//! tasks' order. A sixth is for the tasks of one long phase, which are taken
//! ahead of the others (`take`).
//!
//! After the arrays are moved, a step that fails leaves the title's count
//! at five: the moved arrays alone change nothing it does.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use larp_game::subrender::{Act, By, Fill, Subrender, Table};

/// The build's recording threads, and the elements it has by slot.
const BUILT: usize = 5;

struct Live {
    table: &'static Subrender,
    base: usize,
    /// Where each of the table's arrays is now.
    homes: Vec<usize>,
    /// The index bytes of the threads added.
    added: &'static [u8],
}

static LIVE: OnceLock<Live> = OnceLock::new();

/// The element of an added thread (its number among the added ones, its
/// index byte) in an array addressed by `by`.
fn element(by: By, k: usize, index: u8) -> usize {
    match by {
        By::Slot => index as usize + 1,
        By::Worker => index as usize,
        By::Thread | By::Rank => BUILT + k,
    }
}

/// The elements the build has in an array, and the elements it gets.
fn elements(by: By, highest: u8) -> (usize, usize) {
    match by {
        By::Slot => (BUILT + 1, highest as usize + 2),
        By::Worker => (BUILT, highest as usize + 1),
        By::Thread | By::Rank => (BUILT, 16),
    }
}

/// The bytes a moved array gets: every row where it is, and the last one
/// as long as the highest element needs.
fn room(t: &Table, highest: u8) -> usize {
    let (built, all) = elements(t.by, highest);
    t.len - built * t.stride + all * t.stride
}

impl Live {
    /// Calls `each` with the address of every added thread's element in
    /// every row of array `i`, and of the build's last element in that row.
    fn added_elements(&self, i: usize, mut each: impl FnMut(usize, usize)) {
        let t = &self.table.tables[i];
        let (built, _) = elements(t.by, 0);
        for &row in t.rows {
            let first = self.homes[i] + row;
            for (k, &index) in self.added.iter().enumerate() {
                each(first + element(t.by, k, index) * t.stride, first + (built - 1) * t.stride);
            }
        }
    }
}

/// The pointers a texture's state record would hold for the queue slots
/// behind the build's five (two for each: `first_use_rec`, `worker_xrec`),
/// by the record's address. A record's cells are never taken away: the
/// title clears a record it allocates, and so are they then.
static TRACK: std::sync::RwLock<Option<std::collections::HashMap<usize, &'static [std::sync::atomic::AtomicU64; 6]>>> = std::sync::RwLock::new(None);

/// Where record `entry` keeps pointer `kind` (0, 1) of queue slot `slot`
/// (5 to 7).
extern "C" fn track_cell(entry: usize, slot: usize, kind: usize) -> *const std::sync::atomic::AtomicU64 {
    let at = ((slot - BUILT) * 2 + kind).min(5);
    if let Some(cells) = TRACK.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|map| map.get(&entry)) {
        return &cells[at];
    }
    let mut map = TRACK.write().unwrap_or_else(|e| e.into_inner());
    let cells = *map.get_or_insert_with(Default::default).entry(entry).or_insert_with(|| Box::leak(Box::new([const { std::sync::atomic::AtomicU64::new(0) }; 6])));
    &cells[at]
}

/// After the title cleared a record it just allocated (`entry`).
fn track_made(entry: usize, _: usize) {
    if let Some(cells) = TRACK.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|map| map.get(&entry)) {
        for cell in cells.iter() {
            cell.store(0, Ordering::Relaxed);
        }
    }
}

/// A view as the title keeps it (`rage_tex_view`): the texture at +8, the
/// range of its last transition at +0x12, its descriptor at +0x18.
#[repr(C, align(16))]
struct View([u8; 32]);

/// An added thread's views of the shadow maps' depth targets, by the row,
/// the thread and the target.
static SHADOW_VIEWS: std::sync::RwLock<Option<std::collections::HashMap<(usize, usize, usize), usize>>> = std::sync::RwLock::new(None);

/// The view of target `index` of the row at `row` for the thread whose
/// index byte is `scaled / 16`. The title's five views of a target differ
/// in nothing but the range each thread writes before it uses its own
/// (they have one descriptor), and a use begins and ends within one call
/// on one thread: an added thread's is a copy of the first thread's, taken
/// again at every use so that it follows the title's making the views anew.
extern "C" fn shadow_view(row: usize, scaled: usize, index: usize) -> usize {
    let key = (row, scaled >> 4, index);
    let known = SHADOW_VIEWS.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|map| map.get(&key).copied());
    let view = known.unwrap_or_else(|| {
        let mut map = SHADOW_VIEWS.write().unwrap_or_else(|e| e.into_inner());
        *map.get_or_insert_with(Default::default).entry(key).or_insert_with(|| Box::leak(Box::new(View([0; 32]))) as *mut View as usize)
    });
    unsafe {
        let first = *((*(row as *const usize) + index * 8) as *const usize);
        std::ptr::copy_nonoverlapping(first as *const u8, view as *mut u8, 32);
    }
    view
}

unsafe extern "C" {
    fn larp_shadow_view_r12();
    fn larp_shadow_view_r15();
    fn larp_track_load_first();
    fn larp_track_store_first();
    fn larp_track_clear_second();
    fn larp_track_load_second();
    fn larp_track_store_second();
    fn larp_track_clear_first();
}

// One routine for each of the six instructions (`track_slots`), called in
// its place: the instruction itself for a slot below five, else the same
// on the cell `track_cell` gives. `larp_track_cell` takes the record,
// the slot and the kind on the stack, returns the cell in rax and keeps
// every other register and the flags; the two that clear keep the flags
// themselves, the others stand before a `test` or a `cmp`.
std::arch::global_asm!(
    "
    .globl larp_track_cell
larp_track_cell:
    pushfq
    push rbp
    mov rbp, rsp
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    lea rsp, [rsp - 0x80]
    and rsp, -16
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    movups [rsp + 0x60], xmm4
    movups [rsp + 0x70], xmm5
    mov rcx, [rbp + 40]
    mov rdx, [rbp + 32]
    mov r8, [rbp + 24]
    call {cell}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    movups xmm4, [rsp + 0x60]
    movups xmm5, [rsp + 0x70]
    lea rsp, [rbp - 48]
    pop r11
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rcx
    pop rbp
    popfq
    ret

    .globl larp_shadow_view
larp_shadow_view:
    pushfq
    push rbp
    mov rbp, rsp
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    lea rsp, [rsp - 0x80]
    and rsp, -16
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    movups [rsp + 0x60], xmm4
    movups [rsp + 0x70], xmm5
    mov rcx, [rbp + 40]
    mov rdx, [rbp + 32]
    mov r8, [rbp + 24]
    call {view}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    movups xmm4, [rsp + 0x60]
    movups xmm5, [rsp + 0x70]
    lea rsp, [rbp - 48]
    pop r11
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rcx
    pop rbp
    popfq
    ret

    .globl larp_shadow_view_r12
larp_shadow_view_r12:
    pushfq
    cmp eax, 80
    jae 1f
    mov rax, [rax + rdx]
    mov r12, [rax + rcx*8]
    popfq
    ret
1:  push rdx
    push rax
    push rcx
    call larp_shadow_view
    lea rsp, [rsp + 24]
    mov r12, rax
    popfq
    ret

    .globl larp_shadow_view_r15
larp_shadow_view_r15:
    pushfq
    cmp eax, 80
    jae 1f
    mov rax, [rax + rdx]
    mov r15, [rax + rcx*8]
    popfq
    ret
1:  push rdx
    push rax
    push rcx
    call larp_shadow_view
    lea rsp, [rsp + 24]
    mov r15, rax
    popfq
    ret

    .globl larp_track_load_first
larp_track_load_first:
    cmp edi, 5
    jae 1f
    mov r12, [r13 + rdi*8]
    ret
1:  push rax
    push r13
    push rdi
    push 0
    call larp_track_cell
    lea rsp, [rsp + 24]
    mov r12, [rax]
    pop rax
    ret

    .globl larp_track_store_first
larp_track_store_first:
    cmp edi, 5
    jae 1f
    mov [r13 + rdi*8], r12
    ret
1:  push rax
    push r13
    push rdi
    push 0
    call larp_track_cell
    lea rsp, [rsp + 24]
    mov [rax], r12
    pop rax
    ret

    .globl larp_track_clear_second
larp_track_clear_second:
    pushfq
    cmp edi, 5
    jae 1f
    mov qword ptr [r13 + rdi*8 + 0x28], 0
    popfq
    ret
1:  push rax
    push r13
    push rdi
    push 1
    call larp_track_cell
    lea rsp, [rsp + 24]
    mov qword ptr [rax], 0
    pop rax
    popfq
    ret

    .globl larp_track_load_second
larp_track_load_second:
    cmp r12d, 5
    jae 1f
    mov rbx, [r14 + r12*8 + 0x28]
    ret
1:  push rax
    push r14
    push r12
    push 1
    call larp_track_cell
    lea rsp, [rsp + 24]
    mov rbx, [rax]
    pop rax
    ret

    .globl larp_track_store_second
larp_track_store_second:
    cmp r12d, 5
    jae 1f
    mov [r14 + r12*8 + 0x28], rbx
    ret
1:  push rax
    push r14
    push r12
    push 1
    call larp_track_cell
    lea rsp, [rsp + 24]
    mov [rax], rbx
    pop rax
    ret

    .globl larp_track_clear_first
larp_track_clear_first:
    pushfq
    cmp r12d, 5
    jae 1f
    mov qword ptr [r14 + r12*8], 0
    popfq
    ret
1:  push rax
    push r14
    push r12
    push 0
    call larp_track_cell
    lea rsp, [rsp + 24]
    mov qword ptr [rax], 0
    pop rax
    popfq
    ret
    ",
    cell = sym track_cell,
    view = sym shadow_view,
);

/// `frame_run_render_phases` as it was.
static RUN_PHASES: AtomicUsize = AtomicUsize::new(0);

/// In place of `frame_run_render_phases(list)`, whose first call makes the
/// recording threads: before that call, the added threads' elements of the
/// arrays marked so become copies of the build's last one (which no thread
/// has had for its own yet), their wait semaphores are made, and the
/// setters start to run for them too.
extern "system" fn run_phases(list: usize, b: usize, c: usize, d: usize) -> u64 {
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        let Some(live) = LIVE.get() else { return };
        let s = live.table;
        for (i, t) in s.tables.iter().enumerate() {
            if t.fill == Fill::Copy {
                // SAFETY: elements of an array of ours, `stride` long each;
                // no thread has an added element's index yet.
                live.added_elements(i, |element, last| unsafe {
                    std::ptr::copy_nonoverlapping(last as *const u8, element as *mut u8, t.stride);
                    for &at in t.fix {
                        let pointer = (element + at) as *mut usize;
                        if let Some(inside) = pointer.read().checked_sub(last).filter(|&inside| inside < t.stride) {
                            pointer.write(element + inside);
                        }
                    }
                });
            }
        }
        // SAFETY: the title's own maker of these semaphores, on its render
        // thread; the table of handles is ours, 16 long.
        let create: extern "system" fn(u32) -> usize = unsafe { std::mem::transmute(live.base + s.semaphore_create) };
        live.added_elements(s.wait_semaphores, |element, _| unsafe { (element as *mut usize).write(create(0)) });
        larp_loader::replay_for(live.added);
    });
    if async_shared() {
        if let Some(live) = LIVE.get() {
            async_kinds(live);
        }
        early_rules();
    }
    // SAFETY: the address the detour stored, of the function's moved start.
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(RUN_PHASES.load(Ordering::Acquire)) };
    let result = original(list, b, c, d);
    if async_shared() {
        static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let calls = CALLS.fetch_add(1, Ordering::Relaxed);
        if calls == 0
            && let Some(live) = LIVE.get()
        {
            // The threads are made: a record with no context of its own gives
            // the first back, which the title would else free once for each
            // at its end.
            let share = &live.table.async_share;
            for k in lendable(live).max(1)..BUILT + live.added.len() {
                let record = live.homes[share.threads] + k * live.table.tables[share.threads].stride;
                // SAFETY: an element of an array of ours; only `record_task`
                // is given what the thread reads there, and does not use it.
                unsafe { ((record + share.context_at) as *mut usize).write(0) };
            }
            let made = CONTEXTS.lock().unwrap_or_else(|e| e.into_inner()).all.len();
            tracing::info!(
                "recording threads: {made} async compute contexts to lend; timelines {:?}",
                NUMBERS.lock().unwrap_or_else(|e| e.into_inner()).free.iter().map(|&(number, _)| number).collect::<Vec<u8>>()
            );
        } else if calls % 600 == 0 {
            let [tasks, waits, us] = [0, 1, 2].map(|i| LENT[i].swap(0, Ordering::Relaxed));
            tracing::info!(
                "recording threads: async compute contexts lent {tasks} times in 600 frames, {waits} waited, {:.2} ms a frame",
                us as f64 / 6e5
            );
            let [waits, us, ahead] = [0, 1, 2].map(|i| PAGE_WAITS[i].swap(0, Ordering::Relaxed));
            tracing::info!("recording threads: {waits} waits for a page to record into in 600 frames, {:.2} ms a frame; {ahead} tasks taken ahead", us as f64 / 6e5);
            let [sent, late] = [0, 1].map(|i| SENT[i].swap(0, Ordering::Relaxed));
            tracing::info!("recording threads: {sent} pieces of work for async compute in 600 frames, {late} waited for a timeline");
        }
    }
    result
}

/// Whether async compute stays on with added threads (`LARP_SUBRENDER_ASYNC`).
fn async_shared() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_SUBRENDER_ASYNC").is_ok_and(|v| v.trim() == "1"))
}

/// The kinds of work (`asks`) that may go to async compute in this frame.
static KINDS_NOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// `asynckinds=<hex>` in the live file (`LARP_AMBIENT_LIVE`) keeps only those
/// kinds of work on async compute from the next group of tasks on. The tasks
/// have their contexts all the same: some phases use them without asking.
/// `apart=24;23` there, or `LARP_SUBRENDER_APART`, are the phases outside the
/// contexts' order in place of the table's; the first has its own context.
fn async_kinds(live: &Live) {
    static FIXED: OnceLock<Option<String>> = OnceLock::new();
    let fixed = FIXED.get_or_init(|| std::env::var("LARP_SUBRENDER_APART").ok());
    let mut apart = [0u64; 2];
    let mut put = |phase: u32| {
        if phase < 128 {
            apart[phase as usize / 64] |= 1 << (phase % 64);
        }
    };
    match larp_gpu::tune::value("apart").or_else(|| fixed.clone()) {
        Some(phases) => phases.split(';').filter_map(|v| v.trim().parse().ok()).for_each(&mut put),
        None => live.table.async_share.apart.iter().copied().for_each(&mut put),
    }
    let before = [0, 1].map(|i| APART[i].swap(apart[i], Ordering::AcqRel));
    if before != apart {
        let phases: Vec<u32> = (0..128).filter(|&phase| apart[phase as usize / 64] >> (phase % 64) & 1 != 0).collect();
        tracing::info!("recording threads: phases outside the order of the async compute contexts: {phases:?}");
    }
    let kinds = larp_gpu::tune::value("asynckinds").and_then(|v| u32::from_str_radix(v.trim().trim_start_matches("0x"), 16).ok()).unwrap_or(u32::MAX);
    if KINDS_NOW.swap(kinds, Ordering::AcqRel) != kinds {
        tracing::info!("recording threads: kinds of work for async compute: {kinds:#x}");
    }
}

/// The phases (a bit each) outside the order the contexts are lent in
/// (`async_kinds`): it stays the same for a group of tasks.
static APART: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// Whether a task that records `phase` is outside that order.
fn stands_apart(phase: u32) -> bool {
    phase < 128 && APART[phase as usize / 64].load(Ordering::Acquire) >> (phase % 64) & 1 != 0
}

/// Waits for a page to record into and how long (us), and tasks taken ahead.
static PAGE_WAITS: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];
/// The title's wait for a page as it was.
static PAGE_WAIT: AtomicUsize = AtomicUsize::new(0);

/// In place of it: the wait, its time counted for the task.
extern "system" fn page_wait(budget: usize, a: usize, b: usize, c: usize) -> u64 {
    // SAFETY: the address the detour stored, of the function's moved start.
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(PAGE_WAIT.load(Ordering::Acquire)) };
    let start = std::time::Instant::now();
    let result = original(budget, a, b, c);
    let us = start.elapsed().as_micros() as u64;
    PAGE_WAITS[0].fetch_add(1, Ordering::Relaxed);
    PAGE_WAITS[1].fetch_add(us, Ordering::Relaxed);
    TASK_PAGES.set(TASK_PAGES.get() + us as u32);
    result
}

/// Which phases' tasks a recording thread takes ahead of the earlier ones,
/// the most wanted first (`u32::MAX`: none), and whether any task whose
/// input is there goes before one whose is not.
static EARLY: [std::sync::atomic::AtomicU32; 8] = [const { std::sync::atomic::AtomicU32::new(u32::MAX) }; 8];
static READY_FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static EARLY_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `LARP_SUBRENDER_EARLY=24;67;ready`, and `early=` in the live file in its
/// place: the phases, and `ready` for the last.
fn early_rules() {
    static BUILT_IN: OnceLock<String> = OnceLock::new();
    static NOW: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
    let fixed = BUILT_IN.get_or_init(|| std::env::var("LARP_SUBRENDER_EARLY").unwrap_or_default());
    let wanted = larp_gpu::tune::value("early").unwrap_or_else(|| fixed.clone());
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    if now.as_deref() == Some(wanted.as_str()) {
        return;
    }
    let mut phases = wanted.split(';').filter_map(|v| v.trim().parse::<u32>().ok());
    let mut any = false;
    for rule in &EARLY {
        let phase = phases.next().unwrap_or(u32::MAX);
        any |= phase != u32::MAX;
        rule.store(phase, Ordering::Release);
    }
    let ready = wanted.split(';').any(|v| v.trim() == "ready");
    READY_FIRST.store(ready, Ordering::Release);
    EARLY_ON.store(any || ready, Ordering::Release);
    tracing::info!("recording threads: tasks taken ahead: {:?}", if wanted.is_empty() { "none" } else { &wanted });
    *now = Some(wanted);
}

/// The function that lets go of the ring's lock.
static RING_UNLOCK: AtomicUsize = AtomicUsize::new(0);
/// The threads that record a task taken ahead, and whether this one does.
static AHEAD: AtomicUsize = AtomicUsize::new(0);

/// In place of a recording thread's call that lets go of the ring's lock:
/// `take` may give it another task than the one it took, then the call.
#[unsafe(naked)]
unsafe extern "system" fn taken() {
    core::arch::naked_asm!(
        "sub rsp, 0x28",
        "mov rcx, r14",
        "call {take}",
        "mov r14, rax",
        "mov rcx, rbx",
        "add rsp, 0x28",
        "jmp qword ptr [rip + {unlock}]",
        take = sym take,
        unlock = sym RING_UNLOCK,
    )
}

/// The task a recording thread is to record, which took `task` from the
/// ring and still has its lock: `task`, or one that waits behind it and is
/// wanted sooner, whose input is there; `task` then is the ring's next.
///
/// Two threads always take the ring's next, so that the first task still
/// open is with a thread or taken by the next free one: only it may go on
/// without a page or a context that others wait for. Of the tasks with a
/// context for async compute none goes past another, as those are lent in
/// the tasks' order.
extern "system" fn take(task: usize) -> usize {
    if TASK_AHEAD.replace(false) {
        AHEAD.fetch_sub(1, Ordering::AcqRel);
    }
    if task == 0 || !EARLY_ON.load(Ordering::Acquire) {
        return task;
    }
    let Some(live) = LIVE.get() else { return task };
    let share = &live.table.async_share;
    if AHEAD.load(Ordering::Acquire) + 2 >= BUILT + live.added.len() {
        return task;
    }
    let ready_first = READY_FIRST.load(Ordering::Acquire);
    let (ring, many) = (live.base + share.ring.0, share.ring.1);
    // SAFETY: the title's ring under its lock, which this thread has: the
    // elements behind the one taken last are tasks filled before they were
    // put there, or 0 for a thread to end. A task starts with its phase's
    // record's address, and that with the address of what its input is
    // waited for with: a count that is negative once the input is there.
    unsafe {
        let ready = |task: usize| {
            let count = ((task as *const usize).read() as *const usize).read();
            count == 0 || (count as *const i32).read_volatile() < 0
        };
        let rank = |phase: u32| EARLY.iter().position(|rule| rule.load(Ordering::Relaxed) == phase);
        let first = ((live.base + share.ring_first) as *const u32).read_volatile() as usize;
        let waiting = ((live.base + share.ring_waiting) as *const i32).read_volatile().max(0) as usize;
        let element = |k: usize| (ring + (first + 1 + k) % many * 8) as *mut usize;
        let phase = phase_of(live, task);
        let mut lends = !stands_apart(phase);
        const PLAIN: usize = 8;
        let mut best = match rank(phase) {
            Some(rank) if ready(task) => rank,
            _ if ready(task) || !ready_first => PLAIN,
            _ => PLAIN + 1,
        };
        let mut chosen = None;
        for k in 0..waiting.min(many - 1) {
            let other = element(k).read();
            if other == 0 {
                break;
            }
            let phase = phase_of(live, other);
            if !stands_apart(phase) && std::mem::replace(&mut lends, true) {
                continue;
            }
            let at = rank(phase).unwrap_or(if ready_first { PLAIN } else { PLAIN + 1 });
            if at < best && ready(other) {
                best = at;
                chosen = Some((k, other));
            }
        }
        let Some((at, other)) = chosen else { return task };
        for k in (0..at).rev() {
            element(k + 1).write(element(k).read());
        }
        element(0).write(task);
        TASK_AHEAD.set(true);
        AHEAD.fetch_add(1, Ordering::AcqRel);
        PAGE_WAITS[2].fetch_add(1, Ordering::Relaxed);
        other
    }
}

/// The contexts for async compute that can be lent: the title's track slots
/// less the render thread's two and one for each recording thread.
fn lendable(live: &Live) -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    let most = *MOST.get_or_init(|| std::env::var("LARP_SUBRENDER_CONTEXTS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(BUILT + 1));
    (live.table.async_share.tracks - 2).saturating_sub(BUILT + live.added.len()).min(most)
}

/// The recording threads' contexts for async compute, lent task by task and
/// in the tasks' order: a context has four command lists, which it takes in
/// turn and gets back as what they hold is sent on, in the tasks' order too.
/// One that went from a later task to an earlier one would have the earlier
/// wait for a list the later one has, which is not sent on before it.
#[derive(Default)]
struct Contexts {
    /// Those the title made, and those no task has now, the first given back
    /// first.
    all: Vec<usize>,
    free: std::collections::VecDeque<usize>,
    /// The one of the phase that has its own, and whether no task has it now.
    /// Its tasks are recorded in their order whatever the others do.
    own: usize,
    own_free: bool,
    /// Which task has each of the others, and the phase it records.
    lent: Vec<(usize, usize, u32)>,
    /// Contexts kept for tasks no thread has begun: (task's number, context).
    /// A task can wait for its input for milliseconds after a thread took it;
    /// the later ones then go past it, each with a later context.
    kept: Vec<(usize, usize)>,
    /// The first task of the title's present group that is still to be given
    /// one (or needs none), and whether the group's first is recorded.
    next: usize,
    first_done: bool,
}

impl Contexts {
    /// Gives the group's tasks up to `last` their contexts in the tasks'
    /// order, as far as there are any free.
    fn hand_out(&mut self, live: &Live, last: usize) {
        let share = &live.table.async_share;
        while self.next <= last {
            // SAFETY: a task of the title's array, filled before a thread
            // could take it or a later one.
            if !stands_apart(unsafe { phase_of(live, live.base + share.tasks.0 + self.next * share.tasks.1) }) {
                let Some(context) = self.free.pop_front() else { return };
                self.kept.push((self.next, context));
            }
            self.next += 1;
        }
    }
}

/// The phase a task records.
///
/// # Safety
/// `task` is one of the title's, filled: its first field is the address of
/// its phase's record.
unsafe fn phase_of(live: &Live, task: usize) -> u32 {
    unsafe { (((task as *const usize).read() + live.table.async_share.phase_id) as *const u32).read_unaligned() }
}

static CONTEXTS: std::sync::Mutex<Contexts> =
    std::sync::Mutex::new(Contexts { all: Vec::new(), free: std::collections::VecDeque::new(), own: 0, own_free: false, lent: Vec::new(), kept: Vec::new(), next: 0, first_done: false });
static CONTEXT_FREED: std::sync::Condvar = std::sync::Condvar::new();
/// Tasks that had one, those of them that waited, and for how long (us).
static LENT: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

/// The function the title's call at `site` names.
fn callee(base: usize, site: &larp_game::mips::CallSite) -> usize {
    let rel = i32::from_le_bytes([site.bytes[1], site.bytes[2], site.bytes[3], site.bytes[4]]);
    (base + site.rva + 5).wrapping_add_signed(rel as isize)
}

/// In place of the call that makes a recording thread's context for async
/// compute: the call for the first few, whose contexts are the ones lent;
/// for the other threads the first of them, which only says that there is
/// one (`run_phases` takes it out of the thread's record again).
extern "system" fn make_context(settings: usize) -> usize {
    let Some(live) = LIVE.get() else { return 0 };
    let mut contexts = CONTEXTS.lock().unwrap_or_else(|e| e.into_inner());
    if contexts.all.len() >= lendable(live) {
        return contexts.all.first().copied().unwrap_or(0);
    }
    let share = &live.table.async_share;
    // SAFETY: the function the title's call names, on the title's thread, and
    // the title's mask of free track slots, which it changes atomically too.
    let (make, mask): (extern "system" fn(usize) -> usize, _) = unsafe {
        (std::mem::transmute(callee(live.base, &share.make)), std::sync::atomic::AtomicU16::from_ptr((live.base + share.track_mask) as *mut u16))
    };
    // The slots behind the build's are for these contexts, while there are
    // any: the others are out of sight for the call, which takes the lowest.
    let low = (1u16 << share.built_tracks) - 1;
    let hidden = if mask.load(Ordering::Acquire) & !low != 0 { mask.fetch_and(!low, Ordering::AcqRel) & low } else { 0 };
    let context = make(settings);
    mask.fetch_or(hidden, Ordering::AcqRel);
    if context != 0 {
        contexts.all.push(context);
        // SAFETY: a byte of the context just made.
        let number = unsafe { ((context + share.number_at) as *const u8).read() };
        if number as usize >= BUILT {
            NUMBERS.lock().unwrap_or_else(|e| e.into_inner()).free.push((number, 0));
        }
        if contexts.all.len() > BUILT {
            contexts.own = context;
            contexts.own_free = true;
        } else {
            contexts.free.push_back(context);
        }
    }
    context
}

/// The timelines' numbers the recording threads' contexts were made with,
/// given out for each piece of work as it goes into the queue: fewer than
/// there are contexts, and a context reads its own nowhere else. The work of
/// one number has to be sent on in the order of its values, and the queue
/// sends on in the tasks' order, so a task takes only a number no later one
/// has had.
struct Numbers {
    /// (number, the task that had it last) of those no thread has now.
    free: Vec<(u8, u64)>,
    /// The title's groups of tasks so far, and whether the present one's
    /// first task is recorded.
    group: u64,
    first_done: bool,
}
static NUMBERS: std::sync::Mutex<Numbers> = std::sync::Mutex::new(Numbers { free: Vec::new(), group: 1, first_done: false });
static NUMBER_FREED: std::sync::Condvar = std::sync::Condvar::new();
/// Pieces of work sent with one, and those that waited for it.
static SENT: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// The number of a task among all, in their order, as its recording begins.
fn task_begins(live: &Live, index: usize) -> u64 {
    let share = &live.table.async_share;
    let mut numbers = NUMBERS.lock().unwrap_or_else(|e| e.into_inner());
    if numbers.first_done && open_task(live, 0) {
        numbers.group += 1;
        numbers.first_done = false;
    }
    numbers.group * share.tasks.2 as u64 + index as u64
}

/// Whether task `index` of the present group is still to be recorded.
fn open_task(live: &Live, index: usize) -> bool {
    let share = &live.table.async_share;
    // SAFETY: a byte in the title's array of tasks, which it writes when it
    // fills the task and when the task is recorded.
    unsafe { ((live.base + share.tasks.0 + index * share.tasks.1 + share.done_at) as *const u8).read_volatile() == 0 }
}

/// A number for the work of task `seq`. One that no task behind the first
/// open one has had always stays for that, which so never waits for a later
/// task; any other task waits at most until it is the first.
fn take_number(live: &Live, seq: u64) -> (u8, u64) {
    let many = live.table.async_share.tasks.2 as u64;
    let mut numbers = NUMBERS.lock().unwrap_or_else(|e| e.into_inner());
    let mut waited = false;
    loop {
        let group = seq - seq % many;
        let first = (0..(seq % many) as usize).find(|&k| open_task(live, k)).map_or(seq, |k| group + k as u64);
        let kept = |but: usize| numbers.free.iter().enumerate().any(|(i, &(_, last))| i != but && last <= first);
        let best = (0..numbers.free.len())
            .filter(|&i| numbers.free[i].1 <= seq && (first == seq || kept(i)))
            .max_by_key(|&i| numbers.free[i].1);
        if let Some(best) = best {
            SENT[0].fetch_add(1, Ordering::Relaxed);
            SENT[1].fetch_add(waited as u64, Ordering::Relaxed);
            return numbers.free.swap_remove(best);
        }
        waited = true;
        let (now, late) = NUMBER_FREED.wait_timeout(numbers, std::time::Duration::from_secs(2)).unwrap_or_else(|e| e.into_inner());
        numbers = now;
        if late.timed_out() {
            tracing::warn!("recording threads: task {seq} waits for a timeline of async compute; the first open is {first}, free {:?}", numbers.free);
        }
    }
}

/// The function that puts a piece of work into the async queue.
static SEND: AtomicUsize = AtomicUsize::new(0);

/// In place of its two calls: the call, for a recording thread's task with a
/// number that is its for as long as it runs.
#[allow(clippy::too_many_arguments)]
extern "system" fn send(queue: usize, out: usize, order: usize, number: usize, work: usize, last: usize, a: usize, b: usize) -> u64 {
    // SAFETY: the function the title's calls name.
    let original: extern "system" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(SEND.load(Ordering::Acquire)) };
    let seq = TASK_SEQ.get();
    let (Some(live), true) = (LIVE.get(), seq != u64::MAX) else { return original(queue, out, order, number, work, last, a, b) };
    let (mine, _) = take_number(live, seq);
    let result = original(queue, out, order, mine as usize, work, last - (number & 0xFF) * 8 + mine as usize * 8, a, b);
    NUMBERS.lock().unwrap_or_else(|e| e.into_inner()).free.push((mine, seq));
    NUMBER_FREED.notify_all();
    result
}

/// The context of `task`, which records `phase`, once every earlier task
/// has or keeps its own and one is free; 0 for a task that needs none. There
/// is no going on without: some phases use the context they expect without
/// asking.
fn borrow_context(live: &Live, task: usize, phase: u32) -> usize {
    let share = &live.table.async_share;
    let (tasks, size, many) = share.tasks;
    let first = live.base + tasks;
    let index = task.wrapping_sub(first) / size;
    let mut contexts = CONTEXTS.lock().unwrap_or_else(|e| e.into_inner());
    if contexts.all.is_empty() || index >= many {
        return 0;
    }
    // SAFETY: the first task of the title's array, a byte it writes when it
    // fills the task and when the task is recorded.
    let filled = unsafe { ((first + share.done_at) as *const u8).read_volatile() } == 0;
    if contexts.first_done && filled {
        // The first is there again: a new group, which the title starts when
        // every task of the last is recorded.
        contexts.next = 0;
        contexts.first_done = false;
        if timed() {
            say_times();
        }
    }
    if stands_apart(phase) {
        // One such task a group, so it is there; a second at once, or one
        // of another phase, does without (`close_without`).
        if contexts.own_free && share.apart.first() == Some(&phase) {
            contexts.own_free = false;
            return contexts.own;
        }
        return 0;
    }
    LENT[0].fetch_add(1, Ordering::Relaxed);
    let mut start = None;
    let context = loop {
        contexts.hand_out(live, index);
        if let Some(at) = contexts.kept.iter().position(|&(kept, _)| kept == index) {
            break contexts.kept.swap_remove(at).1;
        }
        let start = *start.get_or_insert_with(std::time::Instant::now);
        let (now, late) = CONTEXT_FREED.wait_timeout(contexts, std::time::Duration::from_secs(2)).unwrap_or_else(|e| e.into_inner());
        contexts = now;
        if late.timed_out() {
            let holders: Vec<(u32, bool)> = contexts.lent.iter().map(|&(_, holder, phase)| (phase, holder > task)).collect();
            tracing::warn!(
                "recording threads: phase {phase} (task {index}, next {}, kept {:?}) waits {} s for an async compute context; phases that have one (and whether later): {holders:?}",
                contexts.next,
                contexts.kept,
                start.elapsed().as_secs()
            );
        }
    };
    contexts.lent.push((context, task, phase));
    drop(contexts);
    if let Some(start) = start {
        LENT[1].fetch_add(1, Ordering::Relaxed);
        LENT[2].fetch_add(start.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
    context
}

/// `LARP_SUBRENDER_TIMES=1`: of one group of tasks in 90, when each task
/// began, had its context and ended, on which thread, and how long it waited
/// for pages.
static TIMES: std::sync::Mutex<(u32, Option<std::time::Instant>, Vec<(usize, u32, u32, [u32; 4])>)> = std::sync::Mutex::new((0, None, Vec::new()));

fn timed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_SUBRENDER_TIMES").is_ok_and(|v| v.trim() == "1"))
}

/// Keeps a task's times; the group before is said at the first of a new one.
fn keep_times(index: usize, phase: u32, at: [std::time::Instant; 3]) {
    let mut times = TIMES.lock().unwrap_or_else(|e| e.into_inner());
    let zero = *times.1.get_or_insert(at[0]);
    let us = at.map(|t| t.saturating_duration_since(zero).as_micros() as u32);
    // SAFETY: the calling thread's own number.
    let thread = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    times.2.push((index, phase, thread, [us[0], us[1], us[2], TASK_PAGES.get()]));
}

fn say_times() {
    let mut times = TIMES.lock().unwrap_or_else(|e| e.into_inner());
    times.0 += 1;
    let kept = std::mem::take(&mut times.2);
    times.1 = None;
    if times.0 % 90 == 0 {
        let text: Vec<String> = kept.iter().map(|(i, phase, thread, us)| format!("{i}:{phase}:{thread}:{}:{}:{}:{}", us[0], us[1], us[2], us[3])).collect();
        tracing::info!("recording threads: times (task:phase:thread:begun:context:ended:page wait, us) {}", text.join(" "));
    }
}

thread_local! {
    /// The phase the task on this thread records.
    static TASK_PHASE: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
    /// Its number among all tasks (`task_begins`; `u64::MAX`: none).
    static TASK_SEQ: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
    /// How long it waited for pages (us), and whether it was taken ahead.
    static TASK_PAGES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static TASK_AHEAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Closes `task`, which had no context for async compute, in the queue that
/// sends on what the tasks record for it: that goes from one task to the
/// next only once each is closed, which its context does otherwise, used or
/// not. Left open, no later task's work is ever sent and the title stops
/// when its command lists are used up.
fn close_without(live: &Live, task: usize) {
    let share = &live.table.async_share;
    // SAFETY: the title's queue and its functions, called as the title does
    // at a task's end, on the thread that recorded it; the task's number
    // stays until the group is over. The slot's first eight bytes only ever
    // change atomically, by the title's sixteen or by these eight.
    unsafe {
        let queue = ((live.base + share.queue) as *const usize).read();
        let order = ((task + share.order_at) as *const u32).read();
        if queue == 0 {
            return;
        }
        let slot: extern "system" fn(usize, u32) -> usize = std::mem::transmute(live.base + share.slot);
        let advance: extern "system" fn(usize, u32, u8) = std::mem::transmute(live.base + share.advance);
        let state = std::sync::atomic::AtomicU64::from_ptr(slot(queue, order) as *mut u64);
        let mut now = state.load(Ordering::Acquire);
        while now >> 32 & 0xFF == 0 {
            match state.compare_exchange_weak(now, now | 3 << 32, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return,
                Err(other) => now = other,
            }
        }
        // The queue waits at this task: on to the next.
        advance(queue, order, 0xFF);
    }
}

/// In place of the call that records a task on a recording thread: the
/// call, with one of the lent contexts for as long as it runs, or with none
/// for a phase that never uses one.
extern "system" fn record_task(task: usize, graphics: usize, _own: usize) -> u64 {
    let Some(live) = LIVE.get() else { return 0 };
    let share = &live.table.async_share;
    // SAFETY: the function the title's call names, and the task it is for.
    let (record, phase) = unsafe {
        let record: extern "system" fn(usize, usize, usize) -> u64 = std::mem::transmute(callee(live.base, &share.record));
        (record, phase_of(live, task))
    };
    TASK_PHASE.set(phase);
    TASK_PAGES.set(0);
    let index = task.wrapping_sub(live.base + share.tasks.0) / share.tasks.1;
    TASK_SEQ.set(if index < share.tasks.2 { task_begins(live, index) } else { u64::MAX });
    let begun = std::time::Instant::now();
    let context = borrow_context(live, task, phase);
    let had = std::time::Instant::now();
    // SAFETY: two contexts of the title's, longer than that; no other task
    // has either now, and nothing reads the field between two tasks.
    unsafe {
        ((graphics + share.pair_at) as *mut usize).write(context);
        if context != 0 {
            ((context + share.pair_at) as *mut usize).write(graphics);
        }
    }
    let result = record(task, graphics, context);
    if timed() {
        keep_times(index, phase, [begun, had, std::time::Instant::now()]);
    }
    if context == 0 && !CONTEXTS.lock().unwrap_or_else(|e| e.into_inner()).all.is_empty() {
        close_without(live, task);
    }
    if context != 0 {
        // SAFETY: as above.
        unsafe {
            ((graphics + share.pair_at) as *mut usize).write(0);
            ((context + share.pair_at) as *mut usize).write(0);
        }
    }
    let first = task == live.base + share.tasks.0;
    TASK_SEQ.set(u64::MAX);
    // The first open task may be another now: under the lock, so that no
    // thread that just looked misses it.
    NUMBERS.lock().unwrap_or_else(|e| e.into_inner()).first_done |= first;
    NUMBER_FREED.notify_all();
    if context != 0 || first {
        let mut contexts = CONTEXTS.lock().unwrap_or_else(|e| e.into_inner());
        contexts.first_done |= first;
        if context != 0 {
            if context == contexts.own {
                contexts.own_free = true;
            } else {
                contexts.lent.retain(|&(lent, ..)| lent != context);
                contexts.free.push_back(context);
            }
        }
        drop(contexts);
        CONTEXT_FREED.notify_all();
    }
    result
}

/// The function of `asks` as it was.
static ASKS: AtomicUsize = AtomicUsize::new(0);

/// In place of the title's question whether work of `kind` goes to async
/// compute: no, for a task that has no context for it, which the title then
/// records on the graphics queue as with its switch off.
extern "system" fn asks(kind: u32) -> u64 {
    // SAFETY: the address the detour stored, of the function's moved start.
    let original: extern "system" fn(u32) -> u64 = unsafe { std::mem::transmute(ASKS.load(Ordering::Acquire)) };
    let answer = original(kind);
    if answer as u8 == 0 {
        return answer;
    }
    if kind & KINDS_NOW.load(Ordering::Acquire) == 0 {
        return 0;
    }
    let (Some(live), Some(tls)) = (LIVE.get(), larp_loader::title_tls_index()) else { return answer };
    // SAFETY: this thread's TLS block of the title's, which the function
    // just read its flags from.
    let (recording, context) = unsafe {
        let array: *const usize;
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags));
        let block = array.add(tls as usize).read();
        (
            ((block + live.table.flag_at) as *const u8).read() == 1,
            ((block + live.table.async_share.tls_context_at) as *const usize).read(),
        )
    };
    if !recording {
        return answer;
    }
    let without = context == 0;
    // The kinds each phase asked for, with a context and without.
    static SEEN: [[std::sync::atomic::AtomicU32; 2]; 128] = [const { [const { std::sync::atomic::AtomicU32::new(0) }; 2] }; 128];
    let phase = TASK_PHASE.get();
    if let Some(seen) = SEEN.get(phase as usize).map(|seen| &seen[without as usize])
        && seen.load(Ordering::Relaxed) & kind != kind
        && seen.fetch_or(kind, Ordering::Relaxed) & kind != kind
    {
        let told = if without { "has no context: told no" } else { "has one" };
        tracing::info!("recording threads: phase {phase} asked for async compute (kind {kind:#x}) and {told}");
    }
    if without { 0 } else { answer }
}

/// The function of `reset` as it was.
static RESET: AtomicUsize = AtomicUsize::new(0);

/// In place of the function that sets every element of an array to -1: the
/// function, then the same for the added threads' elements.
extern "system" fn reset(a: usize, b: usize, c: usize, d: usize) -> u64 {
    // SAFETY: the address the detour stored, of the function's moved start.
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(RESET.load(Ordering::Acquire)) };
    let result = original(a, b, c, d);
    if let Some(live) = LIVE.get() {
        let i = live.table.reset.1;
        let stride = live.table.tables[i].stride;
        // SAFETY: elements of an array of ours.
        live.added_elements(i, |element, _| unsafe { std::ptr::write_bytes(element as *mut u8, 0xFF, stride) });
    }
    result
}

/// After call `k` of `built`, whose rcx was `first`: the same for each
/// added thread's element, which lies as far behind the build's last as
/// its index says.
fn built(first: usize, k: usize) {
    let Some(live) = LIVE.get() else { return };
    let built = &live.table.built[k];
    let (count, _) = elements(built.by, 0);
    let rel = i32::from_le_bytes([built.call.bytes[1], built.call.bytes[2], built.call.bytes[3], built.call.bytes[4]]);
    let callee = (live.base + built.call.rva + 5).wrapping_add_signed(rel as isize);
    for &row in built.rows {
        let last = first.wrapping_add_signed(row);
        for (k, &index) in live.added.iter().enumerate() {
            let added = match built.into {
                Some(table) => live.homes[table] + element(built.by, k, index) * built.stride,
                None => last + (element(built.by, k, index) - (count - 1)) * built.stride,
            };
            // SAFETY: an element of an array of ours, or of an object the
            // title allocated as long as `grown` says; the function is the
            // one the title's call names, which takes the element only.
            unsafe {
                match built.act {
                    Act::Call => {
                        let call: extern "system" fn(usize) -> usize = std::mem::transmute(callee);
                        call(added);
                    }
                    Act::Copy => std::ptr::copy_nonoverlapping(last as *const u8, added as *mut u8, built.stride),
                }
            }
        }
    }
}

/// The functions that make and that refresh the slots' viewports, as they
/// were.
static VIEWPORTS_CREATE: AtomicUsize = AtomicUsize::new(0);
static VIEWPORTS_REFRESH: AtomicUsize = AtomicUsize::new(0);

/// The added threads' viewports of the table of seven: allocated if the
/// build's last is and they are not, and its bytes.
fn slot_viewports() {
    let Some(live) = LIVE.get() else { return };
    let v = &live.table.slot_viewports;
    let table = live.homes[v.table] as *mut usize;
    // SAFETY: the table of ours, as long as the highest index needs; the
    // title's allocator, on a thread of the title's.
    unsafe {
        let last = table.add(BUILT + 1).read();
        if last == 0 {
            return;
        }
        let allocate: extern "system" fn(usize) -> usize = std::mem::transmute(live.base + v.allocate);
        for &index in live.added {
            // A thread's slot, and the one after it.
            for entry in [index as usize + 1, index as usize + 2] {
                let mut viewport = table.add(entry).read();
                if viewport == 0 {
                    viewport = allocate(v.size);
                    if viewport == 0 {
                        continue;
                    }
                }
                std::ptr::copy_nonoverlapping(last as *const u8, viewport as *mut u8, v.size);
                table.add(entry).write(viewport);
            }
        }
    }
}

extern "system" fn viewports_create(a: usize, b: usize, c: usize, d: usize) -> u64 {
    // SAFETY: the address the detour stored, of the function's moved start.
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(VIEWPORTS_CREATE.load(Ordering::Acquire)) };
    let result = original(a, b, c, d);
    slot_viewports();
    result
}

extern "system" fn viewports_refresh(a: usize, b: usize, c: usize, d: usize) -> u64 {
    // SAFETY: the address the detour stored, of the function's moved start.
    let original: extern "system" fn(usize, usize, usize, usize) -> u64 = unsafe { std::mem::transmute(VIEWPORTS_REFRESH.load(Ordering::Acquire)) };
    let result = original(a, b, c, d);
    slot_viewports();
    result
}

/// The particle manager's three arrays at its end: (offset, bytes, fill).
fn particle_arrays(s: &Subrender) -> ([(usize, usize, u8); 3], usize) {
    let all = *s.added.iter().max().unwrap_or(&0) as usize + 1;
    let mut at = s.particles.size;
    let arrays = s.particles.arrays.map(|(_, stride, fill)| {
        let array = (at, all * stride, fill);
        at += (all * stride).next_multiple_of(8);
        array
    });
    (arrays, at.next_multiple_of(16))
}

/// The particle manager's constructor as it was.
static PARTICLES: AtomicUsize = AtomicUsize::new(0);

/// In place of the particle manager's constructor: the constructor, then
/// the arrays at the object's end filled as it fills the build's.
extern "system" fn particles(this: usize, b: usize, c: usize, d: usize) -> usize {
    // SAFETY: the address the detour stored, of the function's moved start.
    let original: extern "system" fn(usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(PARTICLES.load(Ordering::Acquire)) };
    let result = original(this, b, c, d);
    if let Some(live) = LIVE.get() {
        for (at, bytes, fill) in particle_arrays(live.table).0 {
            // SAFETY: the object is allocated as long as these arrays need.
            unsafe { std::ptr::write_bytes((this + at) as *mut u8, fill, bytes) };
        }
    }
    result
}

/// The async queue's length with an event for every slot.
fn async_queue_size(s: &Subrender) -> usize {
    (s.async_queue.events_at + (*s.added.iter().max().unwrap_or(&0) as usize + 2) * 8).next_multiple_of(16)
}

/// In place of the call of the async queue's constructor: the call, then
/// an event for every slot behind the build's six.
extern "system" fn async_queue(this: usize, b: usize, c: usize, d: usize) -> usize {
    let Some(live) = LIVE.get() else { return 0 };
    let q = &live.table.async_queue;
    let rel = i32::from_le_bytes([q.construct.bytes[1], q.construct.bytes[2], q.construct.bytes[3], q.construct.bytes[4]]);
    let target = (live.base + q.construct.rva + 5).wrapping_add_signed(rel as isize);
    // SAFETY: the constructor the title's call names, and its own maker of
    // these events; the object is allocated as long as the events need.
    unsafe {
        let constructor: extern "system" fn(usize, usize, usize, usize) -> usize = std::mem::transmute(target);
        let result = constructor(this, b, c, d);
        let create: extern "system" fn() -> usize = std::mem::transmute(live.base + q.event_create);
        for slot in BUILT + 1..(async_queue_size(live.table) - q.events_at) / 8 {
            ((this + q.events_at + slot * 8) as *mut usize).write(create());
        }
        result
    }
}

/// `mov byte [rax + flag], 1` as the title has it, then the index byte:
/// the thread's number (sil) for the build's five, an added one's from
/// `added`, which are consecutive.
fn index_store_stub(s: &Subrender) -> Vec<u8> {
    let mut stub = s.index_store.old.to_vec();
    stub.extend([0x40, 0x80, 0xFE, BUILT as u8, 0x72, 0x04]); // cmp sil, 5; jb +4
    stub.extend([0x40, 0x80, 0xC6, s.added[0] - BUILT as u8]); // add sil, first - 5
    stub.extend([0x40, 0x88, 0xB0]); // mov [rax + index], sil
    stub.extend((s.index_at as u32).to_le_bytes());
    stub.push(0xC3);
    stub
}

/// `movzx r10d, byte [rax + index]` as the title has it, then the
/// thread's number from an added thread's index byte.
fn tag_stub(s: &Subrender) -> Vec<u8> {
    let mut stub = s.tag_index.old.to_vec();
    stub.extend([0x41, 0x80, 0xFA, s.added[0], 0x72, 0x04]); // cmp r10b, first; jb +4
    stub.extend([0x41, 0x83, 0xEA, s.added[0] - BUILT as u8]); // sub r10d, first - 5
    stub.push(0xC3);
    stub
}

/// The recording threads to run, if more than the build's: what
/// `LARP_SUBRENDER_WORKERS` asks for, else `most`.
fn asked(most: usize) -> Option<usize> {
    let Ok(text) = std::env::var("LARP_SUBRENDER_WORKERS") else {
        return (most > BUILT).then_some(most);
    };
    match text.trim().parse::<usize>() {
        Ok(n) if n == BUILT => None,
        Ok(n) if (BUILT + 1..=most).contains(&n) => Some(n),
        _ => {
            tracing::warn!("recording threads: LARP_SUBRENDER_WORKERS={text} is not {BUILT} to {most}; the title keeps its {BUILT}");
            None
        }
    }
}

/// Gives the title in the image at `base` the recording threads
/// [`asked`] says, if it is a build we have the table
/// for. Call before any other hook is placed (a detour's moved
/// instructions would keep an address this aims elsewhere) and before the
/// title runs.
pub fn recording_threads(blake3_hex: &str, base: usize) {
    let Some(s) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.subrender) else {
        tracing::warn!("hook: none for this build (recording threads); the title keeps its {BUILT}");
        return;
    };
    // Eight at most: a recording thread's context takes a bit of a byte.
    let Some(threads) = asked((BUILT + s.added.len().min(larp_loader::MAX_ADDED)).min(8)) else { return };
    let added = &s.added[..threads - BUILT];
    let Some(tls) = larp_loader::title_tls_index() else {
        tracing::warn!("recording threads: the title's TLS index is not known; the title keeps its {BUILT}");
        return;
    };
    let highest = *s.added.iter().max().unwrap_or(&0);

    // 1. The arrays.
    let mut moved: Vec<larp_loader::Moved> = s
        .tables
        .iter()
        .map(|t| larp_loader::Moved { rva: t.rva as u32, len: t.len as u32, room: room(t, highest) as u32, sites: t.sites, extra: t.extra, fields: t.fields })
        .collect();
    if async_shared() {
        let share = &s.async_share;
        moved.extend(share.by_track.iter().map(|&(rva, stride, sites)| larp_loader::Moved {
            rva: rva as u32,
            len: (share.built_tracks * stride) as u32,
            room: (share.tracks * stride) as u32,
            sites,
            extra: &[],
            fields: &[],
        }));
    }
    // SAFETY: the table is for this exact image (its hash), mapped at
    // `base`; no title code has run and no hook is placed.
    let homes = match unsafe { larp_loader::move_data(base, &moved) } {
        Ok(homes) => homes,
        Err(e) => {
            tracing::warn!("recording threads: the title's arrays not moved: {e}; the title keeps its {BUILT}");
            return;
        }
    };
    let sites: u32 = s.tables.iter().map(|t| t.sites).sum();
    tracing::debug!("hook: recording threads: {} arrays moved, {sites} instructions aimed at them", s.tables.len());
    let live = LIVE.get_or_init(|| Live { table: s, base, homes, added });
    for (i, t) in s.tables.iter().enumerate() {
        if t.fill == Fill::Ones {
            // SAFETY: elements of an array of ours.
            live.added_elements(i, |element, _| unsafe { std::ptr::write_bytes(element as *mut u8, 0xFF, t.stride) });
        }
    }

    match place(s, base, tls, threads) {
        Ok(replayed) => tracing::info!(
            "recording threads: {threads} (index bytes {added:?} for the added ones), {replayed} setters reach each; async compute {}",
            if async_shared() { "on, its contexts lent to the tasks" } else { "off" }
        ),
        Err(e) => tracing::warn!("recording threads: {e}; the title keeps its {BUILT}"),
    }
}

/// Steps 3 to 5, the count last: with any of them missing the title keeps
/// its five threads.
fn place(s: &'static Subrender, base: usize, tls: u32, threads: usize) -> Result<usize, String> {
    // SAFETY (every call below): the table is for this exact image (its
    // hash), mapped at `base`; each patch compares the bytes it replaces,
    // each detour decodes the function it is placed in, and no title code
    // runs yet.
    let patch = |what: &str, rva: usize, old: &[u8], new: &[u8]| unsafe {
        larp_loader::patch(base + rva, old, new).map_err(|e| format!("{what} at title+{rva:#x} not patched: {e}"))
    };
    let ends = |starts: &[usize]| -> Result<Vec<(usize, usize)>, String> {
        let rvas: Vec<u32> = starts.iter().map(|&f| f as u32).collect();
        unsafe { larp_loader::function_ends(base, &rvas) }
            .iter()
            .zip(starts)
            .map(|(end, &start)| end.map(|end| (base + start, base + end as usize)).ok_or(format!("title+{start:#x} is no function of the image")))
            .collect()
    };
    let detour = |what: &str, rva: usize, hook: usize, original: &AtomicUsize| -> Result<(), String> {
        let (start, end) = ends(&[rva])?[0];
        unsafe { larp_loader::detour_found(start, end, hook, original) }.map_err(|e| format!("{what} at title+{rva:#x} not placed: {e}"))
    };
    let with_last = |site: &larp_game::subrender::Site, last: &[u8]| -> Vec<u8> {
        let mut new = site.old.to_vec();
        let at = new.len() - last.len();
        new[at..].copy_from_slice(last);
        new
    };

    // 3. The setters.
    larp_loader::replay_bytes(tls, s.flag_at, s.index_at);
    let dirty = LIVE.get().map_or(0, |live| live.homes[s.dirty_words]);
    larp_loader::replay_dirty(std::array::from_fn(|row| dirty + s.tables[s.dirty_words].rows[row]));
    let starts: Vec<usize> = s.replay.iter().map(|&(start, _)| start).collect();
    let functions: Vec<(usize, usize, u32)> = ends(&starts)?.iter().zip(s.replay).map(|(&(start, end), &(_, dirty))| (start, end, dirty)).collect();
    let failed = unsafe { larp_loader::replay_install(&functions) };
    if let Some((at, e)) = failed.first() {
        return Err(format!("{} of {} setters not detoured, the first at {at:#x}: {e}", failed.len(), s.replay.len()));
    }

    // 5. Arrays inside objects, and elements the title constructs.
    let p = &s.particles;
    let (arrays, size) = particle_arrays(s);
    patch("the particle manager's size", p.alloc.rva, p.alloc.old, &with_last(&p.alloc, &(size as u32).to_le_bytes()))?;
    patch("the particle manager's size", p.free.rva, p.free.old, &with_last(&p.free, &(size as u32).to_le_bytes()))?;
    detour("the particle manager's constructor", p.constructor, particles as *const () as usize, &PARTICLES)?;
    for &(rva, array) in p.uses {
        patch("a particle array's offset", rva, &(p.arrays[array].0 as u32).to_le_bytes(), &(arrays[array].0 as u32).to_le_bytes())?;
    }
    let q = &s.async_queue;
    let size = (async_queue_size(s) as u32).to_le_bytes();
    patch("the async queue's size", q.alloc.rva, q.alloc.old, &with_last(&q.alloc, &size))?;
    patch("the async queue's size", q.free.rva, q.free.old, &with_last(&q.free, &size))?;
    unsafe { larp_loader::call_site(base + q.construct.rva, &q.construct.bytes, async_queue as *const () as usize) }
        .map_err(|e| format!("the async queue's constructor call not replaced: {e}"))?;
    for (k, b) in s.built.iter().enumerate() {
        unsafe { larp_loader::call_after(base + b.call.rva, &b.call.bytes, built, k) }
            .map_err(|e| format!("the call at title+{:#x} not replaced: {e}", b.call.rva))?;
    }
    for (site, size) in s.grown {
        patch("an object's size", site.rva, site.old, &with_last(site, &size.to_le_bytes()))?;
    }
    detour("the slot viewports' maker", s.slot_viewports.create, viewports_create as *const () as usize, &VIEWPORTS_CREATE)?;
    detour("the slot viewports' refresh", s.slot_viewports.refresh, viewports_refresh as *const () as usize, &VIEWPORTS_REFRESH)?;
    detour("the reset of an array", s.reset.0, reset as *const () as usize, &RESET)?;

    // 4. Counted or encoded by thread.
    unsafe { larp_loader::call_stub(base + s.tag_index.rva, s.tag_index.old, &tag_stub(s)) }
        .map_err(|e| format!("the waiter's tag at title+{:#x} not patched: {e}", s.tag_index.rva))?;
    unsafe { larp_loader::call_stub(base + s.index_store.rva, s.index_store.old, &index_store_stub(s)) }
        .map_err(|e| format!("the index byte's store at title+{:#x} not patched: {e}", s.index_store.rva))?;
    // Every rank the table of ours has an entry for; the title fills as
    // many as it has threads and the rest stay 0, which is what a rank
    // without an entry gets.
    for bound in &s.rank_bounds {
        patch("a rank bound", bound.rva, bound.old, &with_last(bound, &[(BUILT + s.added.len() - 1) as u8]))?;
    }
    let routines: [unsafe extern "C" fn(); 6] = [
        larp_track_load_first,
        larp_track_store_first,
        larp_track_clear_second,
        larp_track_load_second,
        larp_track_store_second,
        larp_track_clear_first,
    ];
    for (site, routine) in s.track_slots.iter().zip(routines) {
        // `jmp [rip]` and the routine's address: the title's call of the
        // stub goes on into the routine, which returns to the title.
        let mut stub = vec![0xFF, 0x25, 0, 0, 0, 0];
        stub.extend((routine as usize as u64).to_le_bytes());
        unsafe { larp_loader::call_stub(base + site.rva, site.old, &stub) }
            .map_err(|e| format!("a state record's slot at title+{:#x} not patched: {e}", site.rva))?;
    }
    let views: [unsafe extern "C" fn(); 2] = [larp_shadow_view_r12, larp_shadow_view_r15];
    for (site, routine) in s.shadow_views.iter().zip(views) {
        let mut stub = vec![0xFF, 0x25, 0, 0, 0, 0];
        stub.extend((routine as usize as u64).to_le_bytes());
        unsafe { larp_loader::call_stub(base + site.rva, site.old, &stub) }
            .map_err(|e| format!("a shadow map's view at title+{:#x} not patched: {e}", site.rva))?;
    }
    unsafe { larp_loader::call_after(base + s.track_made.rva, &s.track_made.bytes, track_made, 0) }
        .map_err(|e| format!("the state record's clearing at title+{:#x} not replaced: {e}", s.track_made.rva))?;
    patch("the contexts' slot mask", s.context_slots.rva, s.context_slots.old, &with_last(&s.context_slots, &[((1u32 << threads) - 1) as u8]))?;
    detour("frame_run_render_phases", s.run_phases, run_phases as *const () as usize, &RUN_PHASES)?;
    if async_shared() {
        let share = &s.async_share;
        for (site, new) in share.widen {
            patch("the count of track slots", site.rva, site.old, new)?;
        }
        for (what, site, hook) in
            [("making", &share.make, make_context as *const () as usize), ("task's use", &share.record, record_task as *const () as usize)]
        {
            unsafe { larp_loader::call_site(base + site.rva, &site.bytes, hook) }
                .map_err(|e| format!("the {what} of an async compute context at title+{:#x} not replaced: {e}", site.rva))?;
        }
        SEND.store(callee(base, &share.send[0]), Ordering::Release);
        for site in &share.send {
            unsafe { larp_loader::call_site(base + site.rva, &site.bytes, send as *const () as usize) }
                .map_err(|e| format!("the sending of async compute at title+{:#x} not replaced: {e}", site.rva))?;
        }
        detour("the question for async compute", share.asks, asks as *const () as usize, &ASKS)?;
        detour("the wait for a page", share.page_wait, page_wait as *const () as usize, &PAGE_WAIT)?;
        RING_UNLOCK.store(callee(base, &share.taken), Ordering::Release);
        unsafe { larp_loader::call_site(base + share.taken.rva, &share.taken.bytes, taken as *const () as usize) }
            .map_err(|e| format!("the taking of a task at title+{:#x} not replaced: {e}", share.taken.rva))?;
        // A budget has eight bits.
        if let Some(pages) = std::env::var("LARP_SUBRENDER_PAGES").ok().and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| (32..=255).contains(n)) {
            // SAFETY: the title's own setting, 0 in the build, read once
            // when it starts; nothing of the title runs yet.
            unsafe { ((base + share.pages) as *mut u32).write(pages) };
            tracing::info!("recording threads: {pages} pages to record into");
        }
    } else {
        patch("async compute's switch", s.async_compute.rva, s.async_compute.old, &with_last(&s.async_compute, &[0]))?;
    }
    patch("the count", s.count.rva, s.count.old, &with_last(&s.count, &(threads as u32).to_le_bytes()))?;
    Ok(s.replay.len())
}
