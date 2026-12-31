// sonic-dev: headless dev harness for the Sonic 1 guest.
//
// Runs the engine without a host: loads a ROM from disk (or
// synthetic content), ticks whole 60 Hz frames, prints
// framehashes, dumps frames/audio, drives scripted input,
// and benchmarks per-frame times against Jeffrey's standard
// (zero individual frames over 10 ms; solid 60 fps).
// Dev-only binary; never ships in a package.
//
// Usage:
//   sonic-dev [--rom PATH] [--frames N] [--framehash]
//             [--dump PATH] [--dump-at F:PATH,F:PATH]
//             [--scene] [--start-level Z A] [--special]
//             [--drive SPEC] [--audio-dump PATH]
//             [--frametimes] [--heavy] [--runs N] [--rom-check]
//
// --start-level Z A uses play order (GHZ0 MZ1 SYZ2 LZ3 SLZ4
// SBZ5 FZ6), act 0-based. --rom-check decompresses/validates
// real ROM streams (blocks/chunks/layouts/PLC/music/SFX/
// demos/special stages) and prints sizes; dev-only.
//
// --drive SPEC: comma list of TOKEN:FRAMES, token letters
//   U D L R A B C S(start), '-' for none. Example:
//   --drive "R:240,RB:12,R:120"

use sonic1::sonic::Sonic;
use sonic1::vdp::{build_test_scene, Vdp};
use sonic1::video::FrameBuffer;
use sonic1::SonicLoop;

// v12 dev: --plan-wp-start routes advance waypoints only
// inside the box (no east-skip claim on westward routes).
#[cfg(feature = "dev-tools")]
static WP_STRICT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

struct Args {
    rom_path: Option<String>,
    frames: u64,
    framehash: bool,
    dump: Option<String>,
    scene: bool,
    start_level: Option<(u8, u8)>,
    special: bool,
    drive: Option<String>,
    audio_dump: Option<String>,
    frametimes: bool,
    heavy: bool,
    runs: u32,
    dump_at: Option<String>,
    rom_check: bool,
    trace: bool,
    trace_objects: bool,
    demo: Option<u8>,
    autopilot: bool,
    record: Option<String>,
    replay: Option<String>,
    warp: Option<(i32, i32)>,
    placements: bool,
    trace_every: u64,
    giant_ring: bool,
    continue_after: bool,
    probe: Option<(i32, i32)>,
    probe_step: i32,
    rings: Option<u16>,
    plan: bool,
    plan_beam: usize,
    plan_seg: u32,
    plan_max: u64,
    plan_rings_weight: f64,
    plan_seed: u64,
    plan_wp: String,
    plan_no_wp: bool,
    plan2: bool,
    plan3: bool,
    plan4: bool,
    plan5: bool,
    plan_noise: f64,
    plan_stagnate: u64,
    plan_wall: u64,
    plan_frontier: usize,
    plan_hweight: f64,
    plan_fweight: f64,
    plan_visit_cap: u32,
    plan_novelty: f64,
    plan_require_emerald: bool,
    plan_prefix: String,
    plan_wp_start: bool,
    plan_target: Option<(i32, i32, i32)>,
    fast_replay: bool,
    nav_path: bool,
    nav_probe: String,
    micro: bool,
    micro_depth: u64,
}

fn parse_args() -> Args {
    let argv: Vec<String> = std::env::args().collect();
    let mut args = Args {
        rom_path: None,
        frames: 60,
        framehash: false,
        dump: None,
        scene: false,
        start_level: None,
        special: false,
        drive: None,
        audio_dump: None,
        frametimes: false,
        heavy: false,
        runs: 3,
        dump_at: None,
        rom_check: false,
        trace: false,
        trace_objects: false,
        demo: None,
        autopilot: false,
        record: None,
        replay: None,
        warp: None,
        placements: false,
        trace_every: 0,
        giant_ring: false,
        continue_after: false,
        probe: None,
        probe_step: 8,
        rings: None,
        plan: false,
        plan_beam: 20,
        plan_seg: 30,
        plan_max: 18000,
        plan_rings_weight: 2.0,
        plan_seed: 0,
        plan_wp: String::new(),
        plan_no_wp: false,
        plan2: false,
        plan3: false,
        plan4: false,
        plan5: false,
        plan_noise: 120.0,
        plan_stagnate: 30000,
        plan_wall: 240,
        plan_frontier: 1400,
        plan_hweight: 12.0,
        plan_fweight: 0.4,
        plan_visit_cap: 6,
        plan_novelty: 22.0,
        plan_require_emerald: false,
        plan_prefix: String::new(),
        plan_target: None,
        fast_replay: false,
        nav_path: false,
        nav_probe: String::new(),
        plan_wp_start: false,
        micro: false,
        micro_depth: 300,
    };
    let mut i: usize = 1;
    while i < argv.len() {
        let arg = argv[i].as_str();
        let next = if i + 1 < argv.len() {
            Some(argv[i + 1].clone())
        } else {
            None
        };
        match arg {
            "--rom" => {
                args.rom_path = next;
                i = i + 1;
            }
            "--frames" => {
                args.frames = next.and_then(|v| v.parse::<u64>().ok()).unwrap_or(60);
                i = i + 1;
            }
            "--runs" => {
                args.runs = next.and_then(|v| v.parse::<u32>().ok()).unwrap_or(3);
                i = i + 1;
            }
            "--dump" => {
                args.dump = next;
                i = i + 1;
            }
            "--drive" => {
                args.drive = next;
                i = i + 1;
            }
            "--audio-dump" => {
                args.audio_dump = next;
                i = i + 1;
            }
            "--start-level" => {
                let z = next.and_then(|v| v.parse::<u8>().ok()).unwrap_or(0);
                let a = if i + 2 < argv.len() {
                    argv[i + 2].parse::<u8>().unwrap_or(0)
                } else {
                    0
                };
                args.start_level = Some((z, a));
                i = i + 2;
            }
            "--dump-at" => {
                args.dump_at = next;
                i = i + 1;
            }
            "--rom-check" => args.rom_check = true,
            "--placements" => args.placements = true,
            "--giant-ring" => args.giant_ring = true,
            "--plan" => args.plan = true,
            "--plan2" => { args.plan = true; args.plan2 = true; }
            "--plan3" => { args.plan = true; args.plan3 = true; }
            "--plan4" => { args.plan = true; args.plan4 = true; }
            "--plan5" => { args.plan = true; args.plan5 = true; }
            "--plan-noise" => { args.plan_noise = next.and_then(|v| v.parse().ok()).unwrap_or(120.0); i += 1; }
            "--plan-stagnate" => { args.plan_stagnate = next.and_then(|v| v.parse().ok()).unwrap_or(30000); i += 1; }
            "--plan-wall" => { args.plan_wall = next.and_then(|v| v.parse().ok()).unwrap_or(240); i += 1; }
            "--plan-frontier" => { args.plan_frontier = next.and_then(|v| v.parse().ok()).unwrap_or(9000); i += 1; }
            "--plan-hweight" => { args.plan_hweight = next.and_then(|v| v.parse().ok()).unwrap_or(12.0); i += 1; }
            "--plan-fweight" => { args.plan_fweight = next.and_then(|v| v.parse().ok()).unwrap_or(0.4); i += 1; }
            "--plan-visit-cap" => { args.plan_visit_cap = next.and_then(|v| v.parse().ok()).unwrap_or(6); i += 1; }
            "--plan-novelty" => { args.plan_novelty = next.and_then(|v| v.parse().ok()).unwrap_or(22.0); i += 1; }
            "--plan-require-emerald" => args.plan_require_emerald = true,
            "--plan-prefix" => { args.plan_prefix = next.clone().unwrap_or_default(); i += 1; }
            "--nav-dump" => args.plan = true,
            "--plan-beam" => { args.plan_beam = next.and_then(|v| v.parse().ok()).unwrap_or(20); i += 1; }
            "--plan-seg" => { args.plan_seg = next.and_then(|v| v.parse().ok()).unwrap_or(30); i += 1; }
            "--plan-max" => { args.plan_max = next.and_then(|v| v.parse().ok()).unwrap_or(18000); i += 1; }
            "--plan-rings-weight" => { args.plan_rings_weight = next.and_then(|v| v.parse().ok()).unwrap_or(2.0); i += 1; }
            "--plan-seed" => { args.plan_seed = next.and_then(|v| v.parse().ok()).unwrap_or(0); i += 1; }
            "--plan-wp" => { args.plan_wp = next.clone().unwrap_or_default(); i += 1; }
            "--plan-no-wp" => args.plan_no_wp = true,
            "--plan-wp-start" => args.plan_wp_start = true,
            "--fast-replay" => args.fast_replay = true,
            "--micro" => args.micro = true,
            "--micro-depth" => { args.micro_depth = next.and_then(|v| v.parse().ok()).unwrap_or(300); i += 1; }
            "--nav-path" => args.nav_path = true,
            "--nav-probe" => { args.nav_probe = next.clone().unwrap_or_default(); i += 1; }
            "--plan-target" => {
                let x = next.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                let y = if i + 2 < argv.len() { argv[i + 2].parse::<i32>().unwrap_or(0) } else { 0 };
                let r = if i + 3 < argv.len() { argv[i + 3].parse::<i32>().unwrap_or(64) } else { 64 };
                args.plan_target = Some((x, y, r));
                i = i + 3;
            }
            "--continue-after" => args.continue_after = true,
            "--probe" => {
                let x = next.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                let y = if i + 2 < argv.len() { argv[i + 2].parse::<i32>().unwrap_or(0) } else { 0 };
                args.probe = Some((x, y));
                i = i + 2;
            }
            "--probe-step" => {
                args.probe_step = next.and_then(|v| v.parse::<i32>().ok()).unwrap_or(8).max(1);
                i = i + 1;
            }
            "--trace-every" => {
                args.trace_every = next.and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                i = i + 1;
            }
            "--trace" => args.trace = true,
            "--trace-objects" => args.trace_objects = true,
            "--autopilot" => args.autopilot = true,
            "--record" => {
                args.record = next;
                i = i + 1;
            }
            "--replay" => {
                args.replay = next;
                i = i + 1;
            }
            "--warp" => {
                let x = next.and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                let y = if i + 2 < argv.len() {
                    argv[i + 2].parse::<i32>().unwrap_or(0)
                } else {
                    0
                };
                args.warp = Some((x, y));
                i = i + 2;
            }
            "--rings" => {
                args.rings = next.and_then(|v| v.parse::<u16>().ok());
                i = i + 1;
            }
            "--demo" => {
                args.demo = next.and_then(|v| v.parse::<u8>().ok());
                i = i + 1;
            }
            "--framehash" => args.framehash = true,
            "--scene" => args.scene = true,
            "--special" => args.special = true,
            "--frametimes" => args.frametimes = true,
            "--heavy" => args.heavy = true,
            "--help" | "-h" => {
                println!("sonic-dev: Sonic the Hedgehog port dev harness");
                println!("Usage: sonic-dev [--rom PATH] [--frames N] [--framehash] [--dump PATH]");
                println!("                 [--scene] [--start-level Z A] [--special]");
                println!("                 [--drive SPEC] [--audio-dump PATH]");
                println!("                 [--frametimes] [--heavy] [--runs N] [--rom-check]");
                std::process::exit(0);
            }
            _ => {
                eprintln!("sonic-dev: unknown argument {arg}");
                std::process::exit(2);
            }
        }
        i = i + 1;
    }
    args
}

// Parse drive spec into per-frame button bitmask function
// data: Vec of (bits, frames).
fn parse_drive(spec: &str) -> Vec<(u8, u64)> {
    let mut out: Vec<(u8, u64)> = Vec::new();
    for part in spec.split(',') {
        let mut it = part.split(':');
        let token = it.next().unwrap_or("-");
        let frames: u64 = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(1);
        let mut bits: u8 = 0;
        for ch in token.chars() {
            match ch {
                'U' => bits = bits | 1,
                'D' => bits = bits | 2,
                'L' => bits = bits | 4,
                'R' => bits = bits | 8,
                'A' => bits = bits | 16,
                'B' => bits = bits | 32,
                'C' => bits = bits | 64,
                'S' => bits = bits | 128,
                _ => (),
            }
        }
        out.push((bits, frames));
    }
    out
}

fn apply_bits(sonic: &mut Sonic, bits: u8) {
    sonic.pad.up = bits & 1 != 0;
    sonic.pad.down = bits & 2 != 0;
    sonic.pad.left = bits & 4 != 0;
    sonic.pad.right = bits & 8 != 0;
    sonic.pad.a = bits & 16 != 0;
    sonic.pad.b = bits & 32 != 0;
    sonic.pad.c = bits & 64 != 0;
    sonic.pad.start = bits & 128 != 0;
}

fn write_wav(path: &str, samples: &[i16]) -> std::io::Result<()> {
    let mut out: Vec<u8> = Vec::new();
    let data_len = (samples.len() * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // stereo
    out.extend_from_slice(&48000u32.to_le_bytes());
    out.extend_from_slice(&(48000u32 * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, out)
}

fn make_sonic(args: &Args) -> Sonic {
    let mut sonic = match &args.rom_path {
        Some(path) => {
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("sonic-dev: cannot read ROM {path}: {e}");
                    std::process::exit(2);
                }
            };
            match Sonic::new(bytes) {
                Ok(s) => {
                    let revision = s.header.revision().map(|r| r as i32).unwrap_or(-1);
                    println!(
                        "sonic-dev: ROM ok, {} bytes, revision {}, checksum {:04x}",
                        s.rom.len(),
                        revision,
                        s.header.checksum_stored
                    );
                    s
                }
                Err(e) => {
                    eprintln!("sonic-dev: ROM rejected: {e}");
                    std::process::exit(1);
                }
            }
        }
        None => Sonic::new_synthetic(),
    };
    if args.heavy {
        sonic.setup_heavy_bench();
    } else if let Some(d) = args.demo {
        sonic.start_demo(d as usize);
    } else if let Some((z, a)) = args.start_level {
        sonic.start_level(z, a);
    } else if args.special {
        sonic.start_level(0, 0);
        sonic.start_special_stage();
    }
    sonic
}

fn bench(args: &Args) {
    // Per-frame tick times over repeated runs. A frame index
    // that is slow in every run is reproducible cost; a slow
    // frame that moves between runs is host noise (the DOOM/
    // Blast reporting rule).
    let frames = args.frames.max(60);
    let mut worst_overall: u128 = 0;
    let mut run: u32 = 0;
    while run < args.runs {
        let mut sonic = make_sonic(args);
        let drive = args.drive.as_ref().map(|d| parse_drive(d));
        let mut times: Vec<u128> = Vec::new();
        let mut f: u64 = 0;
        while f < frames {
            if let Some(d) = &drive {
                apply_drive(&mut sonic, d, f);
            } else if args.heavy || args.start_level.is_some() {
                apply_bits(&mut sonic, 8); // hold right
            }
            let t0 = std::time::Instant::now();
            sonic.tick();
            times.push(t0.elapsed().as_micros());
            f = f + 1;
        }
        let mut sorted = times.clone();
        sorted.sort();
        let mean = times.iter().sum::<u128>() as f64 / times.len() as f64 / 1000.0;
        let p50 = sorted[sorted.len() / 2] as f64 / 1000.0;
        let p99 = sorted[(sorted.len() * 99 / 100).min(sorted.len() - 1)] as f64 / 1000.0;
        let worst = *sorted.last().unwrap_or(&0);
        let worst_idx = times.iter().position(|t| *t == worst).unwrap_or(0);
        let over10 = times.iter().filter(|t| **t > 10_000).count();
        let over16 = times.iter().filter(|t| **t > 16_667).count();
        if worst > worst_overall {
            worst_overall = worst;
        }
        println!(
            "run {}: {} frames, mean {:.3} ms, p50 {:.3} ms, p99 {:.3} ms, worst {:.3} ms at frame {}, over10ms {}, over16.7ms {}, final hash {:08x}",
            run + 1,
            frames,
            mean,
            p50,
            p99,
            worst as f64 / 1000.0,
            worst_idx,
            over10,
            over16,
            sonic.framehash()
        );
        run = run + 1;
    }
    println!(
        "sonic-dev: frametimes done, worst frame across runs {:.3} ms (budget 10 ms, 60 fps = 16.667 ms)",
        worst_overall as f64 / 1000.0
    );
}

fn apply_drive(sonic: &mut Sonic, drive: &[(u8, u64)], frame: u64) {
    let mut acc: u64 = 0;
    for (bits, count) in drive {
        if frame < acc + count {
            apply_bits(sonic, *bits);
            return;
        }
        acc = acc + count;
    }
    apply_bits(sonic, 0);
}

fn rom_check(rom: &[u8]) {
    use sonic1::romdata;
    println!("rom-check: {} bytes", rom.len());
    let zones = ["GHZ", "LZ", "MZ", "SLZ", "SYZ", "SBZ", "FZ"];
    for z in 0..7u8 {
        match romdata::level_header(rom, z) {
            Some(h) => println!(
                "  {} header plc {}/{} art {:#x} blk16 {:#x} blk256 {:#x} music {:#x} palette {}",
                zones[z as usize], h.plc1, h.plc2, h.art_ptr, h.blk16_ptr, h.blk256_ptr,
                h.music, h.palette
            ),
            None => println!("  {} header FAILED", zones[z as usize]),
        }
    }
    // All 19 playable levels load.
    let mut loaded = 0;
    for z in 0..7u8 {
        let acts = if z == 6 { 1 } else { 3 };
        for a in 0..acts {
            match romdata::load_level(rom, z, a) {
                Some(l) => {
                    loaded += 1;
                    println!(
                        "  level z{} a{}: blocks {} chunks {} fg {}x{} bg {}x{} placements {} start ({},{}) bounds L{} R{} T{} B{}",
                        z, a, l.level.blocks.len(), l.level.chunks.len(),
                        l.level.layout.width, l.level.layout.height,
                        l.level.layout.bg_width, l.level.layout.bg_height,
                        l.placements.len(), l.start_x, l.start_y,
                        l.level.boundary_left, l.level.boundary_right,
                        l.level.boundary_top, l.level.boundary_bottom
                    );
                }
                None => println!("  level z{} a{} FAILED", z, a),
            }
        }
    }
    println!("rom-check: {}/19 levels loaded", loaded);
    // PLC execution into a scratch VDP.
    let mut vdp = Vdp::new();
    let mut total_entries = 0;
    for plc in 0..32u8 {
        total_entries += romdata::execute_plc(&mut vdp, rom, plc);
    }
    println!("rom-check: PLC entries loaded {}/189", total_entries);
    // Screens.
    let sega_tiles = romdata::load_nemesis_to_vram(&mut vdp, rom, romdata::OFF_SEGA_ART, 0);
    let sega_words = romdata::load_enigma_map(&mut vdp, rom, romdata::OFF_SEGA_MAP, 0xC000, 32, 0);
    let title_tiles = romdata::load_nemesis_to_vram(&mut vdp, rom, romdata::OFF_EMBLEM_ART, 0);
    let title_words = romdata::load_enigma_map(&mut vdp, rom, romdata::OFF_EMBLEM_MAP, 0xC000, 34, 0);
    println!(
        "rom-check: sega art {} tiles map {} words; title art {} tiles map {} words",
        sega_tiles, sega_words, title_tiles, title_words
    );
    // Music/SFX headers present.
    let mut music_ok = 0;
    for id in 0x81..=0x93u8 {
        if romdata::music_data(rom, id).is_some() {
            music_ok += 1;
        }
    }
    let mut sfx_ok = 0;
    for id in 0xA0..=0xD0u8 {
        if romdata::sfx_data(rom, id).is_some() {
            sfx_ok += 1;
        }
    }
    println!("rom-check: music {}/19 sfx {}/49", music_ok, sfx_ok);
    // Demos.
    for i in 0..4 {
        let pairs = romdata::load_demo(rom, true, i * 2);
        let frames: u32 = pairs.iter().map(|p| p.1 as u32).sum();
        println!("rom-check: attract demo {} pairs {} frames {}", i, pairs.len(), frames);
    }
    for i in 0..8 {
        let pairs = romdata::load_demo(rom, false, i);
        let frames: u32 = pairs.iter().map(|p| p.1 as u32).sum();
        println!("rom-check: credits demo {} pairs {} frames {}", i, pairs.len(), frames);
    }
    // Special stages.
    for stage in 0..6 {
        match romdata::load_special_layout(rom, stage) {
            Some(grid) => {
                let max_id = grid.iter().max().copied().unwrap_or(0);
                let (sx, sy) = romdata::special_start(rom, stage);
                println!(
                    "rom-check: special {} grid {} max id {:#x} start ({},{})",
                    stage + 1, grid.len(), max_id, sx, sy
                );
            }
            None => println!("rom-check: special {} FAILED", stage + 1),
        }
    }
    // Mappings/anim/DPLC.
    let sonic_map = romdata::mappings_at(rom, romdata::OFF_SONIC_MAP);
    let sonic_anim = romdata::anim_at(rom, romdata::OFF_SONIC_ANIM);
    println!(
        "rom-check: sonic mappings {} frames, anim {} scripts, dplc frame1 {:?}",
        sonic_map.map(|m| m.len()).unwrap_or(0),
        sonic_anim.map(|a| a.len()).unwrap_or(0),
        romdata::dplc_frame(rom, 1)
    );
    let mut attrib_ok = 0;
    let mut attrib_total = 0;
    for (id, map_off, _, _) in romdata::OBJECT_ATTRIBUTION {
        if *map_off != 0 {
            attrib_total += 1;
            if romdata::mappings_at(rom, *map_off).is_some() {
                attrib_ok += 1;
            } else {
                println!("rom-check: attribution id {:#x} map {:#x} FAILED", id, map_off);
            }
        }
    }
    println!("rom-check: attribution mappings parse {}/{}", attrib_ok, attrib_total);
    // DAC drum samples decoded from the Z80 driver.
    let dac = romdata::dac_samples(rom);
    for sample in dac.iter() {
        let min = sample.pcm.iter().min().copied().unwrap_or(0);
        let max = sample.pcm.iter().max().copied().unwrap_or(0);
        println!(
            "rom-check: dac {:#x} {} nibbles {} Hz range {}..{}",
            sample.id,
            sample.pcm.len(),
            sample.rate_hz,
            min,
            max
        );
    }
    println!("rom-check: dac samples {}/3", dac.len());
    // Animal spawn tables per internal zone (both random
    // choices) plus subtype 10-20 placement entries.
    let mut animal_ok = 0;
    for z in 0..6u8 {
        for bit in [false, true] {
            match romdata::animal_params(rom, 0, z, bit) {
                Some(p) => {
                    animal_ok += 1;
                    println!(
                        "  animal zone {} rand {} type {} xvel {} bounce {} map {:#x} gfx {:#x}",
                        z, bit as u8, p.animal_type, p.xvel, p.bounce_yvel, p.map_off,
                        p.gfx_word
                    );
                }
                None => println!("  animal zone {} rand {} FAILED", z, bit as u8),
            }
        }
    }
    let mut sub_ok = 0;
    for subtype in 10..=20u8 {
        if romdata::animal_params(rom, subtype, 0, false).is_some() {
            sub_ok += 1;
        }
    }
    println!(
        "rom-check: animal zone params {}/12 subtype params {}/11",
        animal_ok, sub_ok
    );
    // Anim attribution additions parse as scripts.
    for id in [0x82u8, 0x85, 0x86] {
        let anim_off = romdata::attribution(id).map(|a| a.2).unwrap_or(0);
        let scripts = romdata::anim_at(rom, anim_off).map(|a| a.len()).unwrap_or(0);
        println!(
            "rom-check: attribution id {:#x} anim {:#x} scripts {}",
            id, anim_off, scripts
        );
    }
}

fn print_placements(sonic: &Sonic) {
    if let Some(ss) = &sonic.special {
        let (sx, sy) = ss.player_pos();
        println!("special: start {},{} cell {},{}", sx >> 8, sy >> 8,
            ((sx >> 8) - 736).div_euclid(24), ((sy >> 8) - 688).div_euclid(24));
        let grid = ss.grid();
        for y in 0..64usize {
            let mut line = String::new();
            for x in 0..64usize {
                let id = grid[y * 64 + x];
                line.push(match id {
                    0x00 => '.',
                    0x27 => 'G',
                    0x3a => 'o',
                    0x3b..=0x40 => 'E',
                    0x25 => 'B',
                    0x29 => 'U',
                    0x2a => 'D',
                    0x2b => 'R',
                    0x2d..=0x30 => 'g',
                    0x41 => 'h',
                    0x4a => 't',
                    _ if id > 0x4e => ' ',
                    _ => '#',
                });
            }
            println!("{:2} {}", y, line);
        }
    }
    let (w, h, bl, br, bt, bb) = match &sonic.level {
        Some(l) => (l.width_px(), l.height_px(), l.boundary_left, l.boundary_right, l.boundary_top, l.boundary_bottom),
        None => (0, 0, 0, 0, 0, 0),
    };
    println!(
        "placements: zone {} act {} start ({},{}) size {}x{} bounds L{} R{} T{} B{} total {} boss {:?}",
        sonic.flow.zone, sonic.flow.act, sonic.player.x_px(), sonic.player.y_px(),
        w, h, bl, br, bt, bb, sonic.placements.len(),
        sonic.boss.as_ref().map(|b| (b.arena_left >> 8, b.arena_right >> 8, b.base_y >> 8))
    );
    let names: [(u8, &str); 10] = [
        (0x0d, "signpost"), (0x3e, "capsule"), (0x4b, "giant_ring"),
        (0x79, "lamppost"), (0x41, "spring"), (0x26, "monitor"),
        (0x36, "spikes"), (0x5e, "seesaw"), (0x59, "elevator"), (0x72, "teleporter"),
    ];
    for (id, name) in names {
        let mut items: Vec<String> = Vec::new();
        for pl in &sonic.placements {
            if pl.id == id {
                items.push(format!("{},{}s{:02x}{}{}", pl.x, pl.y, pl.subtype, if pl.flip_x {"X"} else {""}, if pl.flip_y {"Y"} else {""}));
            }
        }
        if !items.is_empty() {
            println!("  {} {:02x} n={} {}", name, id, items.len(), items.join(" "));
        }
    }
    // Object id histogram for route-relevant ids.
    let mut counts = [0u32; 256];
    for pl in &sonic.placements {
        counts[pl.id as usize] += 1;
    }
    let mut hist: Vec<String> = Vec::new();
    for id in 0..256usize {
        if counts[id] > 0 {
            hist.push(format!("{:02x}:{}", id, counts[id]));
        }
    }
    println!("  ids {}", hist.join(" "));
    let mut all: Vec<String> = Vec::new();
    let mut pls: Vec<&sonic1::sonic::Placement> = sonic.placements.iter().collect();
    pls.sort_by_key(|pl| pl.x);
    for pl in pls {
        if pl.id != 0x25 {
            // v70 dev audit: flip bits decide fan push
            // direction, staircase step order, spring
            // facing; include them in the all list.
            all.push(format!("{:02x}@{},{}s{:02x}{}{}", pl.id, pl.x, pl.y, pl.subtype, if pl.flip_x {"X"} else {""}, if pl.flip_y {"Y"} else {""}));
        }
    }
    println!("  all {}", all.join(" "));
}

fn main() {
    let args = parse_args();

    if args.rom_check {
        let path = match &args.rom_path {
            Some(p) => p.clone(),
            None => {
                eprintln!("sonic-dev: --rom-check needs --rom PATH");
                std::process::exit(2);
            }
        };
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("sonic-dev: cannot read ROM {path}: {e}");
                std::process::exit(2);
            }
        };
        rom_check(&bytes);
        return;
    }

    if args.scene {
        let mut vdp = Vdp::new();
        let mut fb = FrameBuffer::new();
        let mut f: u64 = 0;
        while f < args.frames {
            build_test_scene(&mut vdp, f + 1);
            vdp.render(&mut fb);
            if args.framehash {
                println!("frame {} hash {:08x}", f + 1, fb.framehash(f + 1));
            }
            f = f + 1;
        }
        println!(
            "sonic-dev: scene, {} frames, final framehash {:08x}",
            args.frames,
            fb.framehash(args.frames)
        );
        if let Some(path) = &args.dump {
            match std::fs::write(path, &fb.rgba) {
                Ok(()) => println!("sonic-dev: dumped {path} ({} bytes RGBA)", fb.rgba.len()),
                Err(e) => {
                    eprintln!("sonic-dev: cannot write {path}: {e}");
                    std::process::exit(1);
                }
            }
        }
        return;
    }

    if args.frametimes {
        bench(&args);
        return;
    }

    if args.rom_path.is_none()
        && args.start_level.is_none()
        && !args.special
        && !args.heavy
        && args.drive.is_none()
    {
        // No-ROM loop path (test pattern), as Phase 0.
        let mut lo = SonicLoop::new();
        let mut f: u64 = 0;
        while f < args.frames {
            lo.step(0);
            if args.framehash {
                println!("frame {} hash {:08x}", lo.frame, lo.fb.framehash(lo.frame));
            }
            f = f + 1;
        }
        lo.present();
        println!(
            "sonic-dev: no ROM, {} frames, final framehash {:08x}",
            args.frames,
            lo.fb.framehash(lo.frame)
        );
        if let Some(path) = &args.dump {
            match std::fs::write(path, &lo.fb.rgba) {
                Ok(()) => println!("sonic-dev: dumped {path} ({} bytes RGBA)", lo.fb.rgba.len()),
                Err(e) => {
                    eprintln!("sonic-dev: cannot write {path}: {e}");
                    std::process::exit(1);
                }
            }
        }
        return;
    }

    let mut sonic = make_sonic(&args);
    if args.placements {
        print_placements(&sonic);
    }
    if let Some((cx, cy)) = args.probe {
        // ASCII collision map, 8px cells, 96x48 around (cx,cy).
        if let Some(level) = &sonic.level {
            println!(
                "probe centre solid {} floor {:?} ceil {:?} wallL {} wallR {} entry {:04x}",
                level.solid_at(cx, cy, 0),
                level.floor_dist(cx, cy, 0),
                level.ceil_dist(cx, cy, 0),
                level.wall_dist_left(cx, cy, 0),
                level.wall_dist_right(cx, cy, 0),
                level.entry_at(cx, cy)
            );
            println!("probe chunk {:02x}", level.chunk_at(cx, cy, false));
            for dx in [-9, 9] {
                for dy in [-19, 19] {
                    let sy = (cy + dy) ^ 15;
                    println!(
                        "probe sensor dx{} dy{} floor_sensor_up {:?} down {:?} ceil {:?} floor {:?}",
                        dx,
                        dy,
                        level.floor_sensor(cx + dx, sy, true),
                        level.floor_sensor(cx + dx, cy + dy, false),
                        level.ceil_dist(cx + dx, cy + dy, 0),
                        level.floor_dist(cx + dx, cy + dy, 0)
                    );
                }
            }
            for dx in [-9, 9] {
                let sy = (cy - 19) ^ 15;
                println!(
                    "probe block dx{} sy{} up {:?} adjacent {:?} entry {:04x} adjentry {:04x}",
                    dx,
                    sy,
                    level.floor_block_debug(cx + dx, sy, true),
                    level.floor_block_debug(cx + dx, sy - 16, true),
                    level.entry_at(cx + dx, sy),
                    level.entry_at(cx + dx, sy - 16)
                );
            }
            for dy in [-9, 9] {
                println!(
                    "probe wallsensor dy{} left {:?} right {:?}",
                    dy,
                    level.wall_sensor((cx - 19) ^ 15, cy + dy, true),
                    level.wall_sensor(cx + 19, cy + dy, false)
                );
            }
            let step = args.probe_step;
            let mut row = cy - 24 * step;
            while row < cy + 24 * step {
                let mut line = format!("{:5} ", row);
                let mut col = cx - 48 * step;
                while col < cx + 48 * step {
                    line.push(if level.solid_at(col, row, 0) { '#' } else { '.' });
                    col += step;
                }
                println!("{}", line);
                row += step;
            }
        }
    }
    // Dev-only warp (boss-arena / giant-ring drives);
    // disclosed in reports, never used for act-completion
    // claims. Applied after the title-card phase: warping
    // before it left the player falling through the floor
    // during the card (Task B warp-launch artefact), and
    // airborne=false with no floor under the warp point
    // snapped/launched unpredictably. Now: pending warp,
    // applied on the first gameplay frame, airborne.
    let mut pending_warp = args.warp;
    if args.plan {
        // Planner applies it after its card pre-roll.
        pending_warp = None;
    }
    if let Some(r) = args.rings {
        // Dev-only ring grant for disclosed giant-ring
        // sequencing tests; never an act-completion claim.
        sonic.player.rings = r;
        println!("sonic-dev: granted {r} rings (dev only)");
    }
    if args.micro {
        run_micro(&args, sonic);
        return;
    }
    if args.plan {
        if args.plan5 {
            run_planner5(&args, sonic);
        } else if args.plan4 {
            run_planner4(&args, sonic);
        } else if args.plan3 {
            run_planner3(&args, sonic);
        } else if args.plan2 {
            run_planner2(&args, sonic);
        } else {
            run_planner(&args, sonic);
        }
        return;
    }
    let drive = args.drive.as_ref().map(|d| parse_drive(d));
    let replay_bits: Vec<u8> = match &args.replay {
        Some(path) => {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            parse_rle(&text)
        }
        None => Vec::new(),
    };
    if args.fast_replay {
        sonic.dev_fast = true;
    }
    let mut autopilot = Autopilot::new();
    autopilot.giant_ring = args.giant_ring;
    let mut recorded: Vec<u8> = Vec::new();
    let start_zone = sonic.flow.zone;
    let start_act = sonic.flow.act;
    let mut best_x = sonic.player.x_px();
    let mut deaths = 0u32;
    let mut was_dead = false;
    let mut boss_min_hits: i32 = 99;
    let mut death_log: Vec<String> = Vec::new();
    let mut best_x_frame: u64 = 0;
    let mut ss_entered = false;
    let mut prev_rings: u16 = 0;
    let mut max_rings: u16 = 0;
    let mut prev_mode = sonic.flow.mode;
    let mut ss_log: Vec<String> = Vec::new();
    let mut ending_seen = false;
    let mut completed = false;
    let dump_at: Vec<(u64, String)> = match &args.dump_at {
        Some(spec) => spec
            .split(',')
            .filter_map(|part| {
                let mut it = part.splitn(2, ':');
                let frame = it.next()?.parse::<u64>().ok()?;
                let path = it.next()?.to_string();
                Some((frame, path))
            })
            .collect(),
        None => Vec::new(),
    };
    let mut audio: Vec<i16> = Vec::new();
    let mut f: u64 = 0;
    while f < args.frames {
        if let Some((wx, wy)) = pending_warp {
            if sonic.act_frames > 0 || sonic.flow.mode != 4 {
                apply_warp(&mut sonic, wx, wy);
                pending_warp = None;
            }
        }
        if args.autopilot {
            let bits = autopilot.decide(&sonic);
            recorded.push(bits);
            apply_bits(&mut sonic, bits);
        } else if !replay_bits.is_empty() {
            let bits = replay_bits.get(f as usize).copied().unwrap_or(0);
            apply_bits(&mut sonic, bits);
        } else if let Some(d) = &drive {
            apply_drive(&mut sonic, d, f);
        }
        sonic.tick();
        if sonic.player.x_px() > best_x {
            best_x = sonic.player.x_px();
            best_x_frame = f + 1;
        }
        if sonic.flow.mode == 5 {
            ss_entered = true;
        }
        if prev_mode == 5 && sonic.flow.mode != 5 {
            ss_log.push(format!(
                "f{} exit emeralds {:06b} lives {} continues {}",
                f + 1, sonic.flow.emeralds, sonic.flow.lives, sonic.flow.continues
            ));
        }
        if prev_mode != 5 && sonic.flow.mode == 5 {
            ss_log.push(format!(
                "f{} enter rings_before {} max_rings {}",
                f + 1, prev_rings, max_rings
            ));
        }
        prev_mode = sonic.flow.mode;
        prev_rings = sonic.player.rings;
        if sonic.player.rings > max_rings {
            max_rings = sonic.player.rings;
        }
        if sonic.flow.mode == 9 || sonic.flow.mode == 10 {
            ending_seen = true;
        }
        if sonic.player.dead && !was_dead {
            deaths += 1;
            death_log.push(format!("f{}@{},{}", f + 1, sonic.player.x_px(), sonic.player.y_px()));
        }
        was_dead = sonic.player.dead;
        if let Some(boss) = &sonic.boss {
            if (boss.hits_left as i32) < boss_min_hits {
                boss_min_hits = boss.hits_left as i32;
            }
        }
        if args.autopilot || !replay_bits.is_empty() {
            // Act completion: zone/act advanced, act-clear
            // mode, special stage entered, or ending.
            if !args.continue_after
                && (sonic.flow.mode == 6
                || sonic.flow.mode == 5
                || sonic.flow.mode == 9
                || ((sonic.flow.zone != start_zone
                    || sonic.flow.act != start_act)
                    && sonic.flow.mode == 4))
            {
                completed = true;
                println!(
                    "autopilot: completed at frame {} mode {} zone {} act {} best_x {} deaths {} boss_min_hits {} rings {}",
                    f + 1, sonic.flow.mode, sonic.flow.zone, sonic.flow.act,
                    best_x, deaths, boss_min_hits, sonic.player.rings
                );
                f = f + 1;
                break;
            }
        }
        if !args.continue_after
            && (args.autopilot || !replay_bits.is_empty())
            && (sonic.flow.mode == 8 || sonic.flow.mode == 1 || sonic.flow.mode == 3)
            && f > 300
        {
            println!("autopilot: failed mode {} at frame {}", sonic.flow.mode, f + 1);
            f = f + 1;
            break;
        }
        if args.trace_objects {
            let mut parts: Vec<String> = Vec::new();
            for idx in 0..128 {
                if let Some(o) = sonic.objects.get(idx) {
                    if o.alive {
                        parts.push(format!("{:02x}@{},{},v{},{}e{:?}r{}s{:02x}", o.id, o.x_px(), o.y_px(), o.xvel, o.yvel, o.extra, o.routine, o.subtype));
                    }
                }
            }
            println!("objects {} {}", f + 1, parts.join(" "));
        }
        if args.trace || (args.trace_every > 0 && (f + 1) % args.trace_every == 0) {
            let p = &sonic.player;
            let ss_s = match &sonic.special {
                Some(ss) => {
                    let (sx, sy) = ss.player_pos();
                    let (vx, vy) = ss.player_vel();
                    format!("ss {},{} v{},{} ang{} rings{} gnd{} res{}", sx >> 8, sy >> 8, vx, vy, ss.angle(), ss.rings(), ss.grounded() as u8, ss.result())
                }
                None => String::new(),
            };
            let boss_s = match &sonic.boss {
                Some(b) => {
                    let (hx, hy) = b.hazard_pos();
                    format!("boss {},{} st{} hits{} haz {},{}", b.x >> 8, b.y >> 8, b.state, b.hits_left, hx >> 8, hy >> 8)
                }
                None => "boss none".to_string(),
            };
            println!(
                "trace {} mode {} x {} y {} gsp {} xvel {} yvel {} angle {} air {} roll {} rings {} cam {} {} {} pad {}{}{}{}",
                f + 1, sonic.flow.mode, p.x, p.y, p.gsp, p.xvel, p.yvel, p.angle,
                p.airborne as u8, p.rolling as u8, p.rings, sonic.camera.x, sonic.camera.y, format!("{} {}", boss_s, ss_s), sonic.pad.left as u8, sonic.pad.right as u8, sonic.pad.down as u8, sonic.pad.b as u8
            );
        }
        audio.extend_from_slice(&sonic.audio_out);
        sonic.audio_out.clear();
        if args.framehash {
            println!("frame {} hash {:08x}", sonic.frame, sonic.framehash());
        }
        for (frame, path) in &dump_at {
            if *frame == f + 1 {
                match std::fs::write(path, &sonic.fb.rgba) {
                    Ok(()) => println!(
                        "sonic-dev: dumped frame {} to {path} hash {:08x}",
                        f + 1,
                        sonic.framehash()
                    ),
                    Err(e) => {
                        eprintln!("sonic-dev: cannot write {path}: {e}");
                        std::process::exit(1);
                    }
                }
            }
        }
        f = f + 1;
    }
    if args.autopilot || !replay_bits.is_empty() {
        println!(
            "autopilot: done completed {} frames {} best_x {} best_x_frame {} deaths {} death_log [{}] boss_min_hits {} ss {} ss_log [{}] ending {} mode {} zone {} act {} player ({},{}) rings {} max_rings {} lives {}",
            completed as u8, f, best_x, best_x_frame, deaths, death_log.join(" "), boss_min_hits, ss_entered as u8, ss_log.join(" "), ending_seen as u8, sonic.flow.mode,
            sonic.flow.zone, sonic.flow.act, sonic.player.x_px(),
            sonic.player.y_px(), sonic.player.rings, max_rings, sonic.flow.lives
        );
        if let Some(path) = &args.record {
            let _ = std::fs::write(path, format_rle(&recorded));
            println!("autopilot: recorded {} frames to {path}", recorded.len());
        }
    }
    println!(
        "sonic-dev: {} frames, mode {}, zone {} act {}, player ({}, {}), rings {}, score {}, final framehash {:08x}, audio {} samples hash {:08x}",
        args.frames,
        sonic.flow.mode,
        sonic.flow.zone,
        sonic.flow.act,
        sonic.player.x_px(),
        sonic.player.y_px(),
        sonic.player.rings,
        sonic.score.score,
        sonic.framehash(),
        audio.len(),
        Sonic::audio_hash(&audio)
    );
    if let Some(path) = &args.dump {
        match std::fs::write(path, &sonic.fb.rgba) {
            Ok(()) => println!("sonic-dev: dumped {path} ({} bytes RGBA)", sonic.fb.rgba.len()),
            Err(e) => {
                eprintln!("sonic-dev: cannot write {path}: {e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(path) = &args.audio_dump {
        match write_wav(path, &audio) {
            Ok(()) => println!("sonic-dev: audio dumped {path} ({} samples)", audio.len()),
            Err(e) => {
                eprintln!("sonic-dev: cannot write {path}: {e}");
                std::process::exit(1);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Autopilot v2 (dev harness only; guest untouched). Reads
// engine state (player/objects/boss/level sensors/placements)
// like DOOM's combat mode and emits pad bits only. No cheats:
// no invincibility/teleport/warp inside the autopilot; the
// harness --warp flag remains a disclosed boss-arena drive and
// is never used for act-completion claims.
//
// Goal-directed: waypoints are the act's lamppost placements
// plus the exit (signpost / prison capsule / giant ring in
// --giant-ring mode), with per-act hint waypoints where the
// route is not monotone in x. Jump timing comes from a floor
// profile scan ahead (solid_at columns), air steering targets
// the waypoint / landing, platforms are ridden to their
// extreme, boss routines predict boss + hazard-ball motion,
// and recovery maneuvers escalate with varied parameters when
// progress stalls or deaths repeat at the same spot.

#[cfg_attr(not(feature = "dev-tools"), allow(dead_code))]
const B_U: u8 = 1;
const B_D: u8 = 2;
const B_L: u8 = 4;
const B_R: u8 = 8;
const B_B: u8 = 32;
const B_S: u8 = 128;

#[derive(Clone)]
pub struct Autopilot {
    pub giant_ring: bool,
    frame: u64,
    jump_hold: u32,
    hold_b: bool,
    prev_bits: u8,
    // Per-act goal state, rebuilt when zone/act changes.
    cur_zone: i32,
    cur_act: i32,
    waypoints: Vec<(i32, i32)>,
    goal: (i32, i32),
    goal_kind: u8, // 0 signpost, 1 capsule, 2 giant ring, 3 none
    wp_idx: usize,
    // Progress / stall tracking.
    anchor: (i32, i32),
    anchor_frame: u64,
    best_px: i32,
    attempt: u32,
    recovery_timer: u32,
    recovery_kind: u32,
    death_x: i32,
    was_dead: bool,
    // Platform riding.
    ride_frames: u32,
    ride_last_dx: i32,
    // Boss.
    boss_last_hits: i32,
    boss_fight_x: Option<i32>,
    // Special stage path target cell.
    ss_target: (i32, i32),
    ss_replan: u64,
}

impl Autopilot {
    pub fn new() -> Autopilot {
        Autopilot {
            giant_ring: false,
            frame: 0,
            jump_hold: 0,
            hold_b: false,
            prev_bits: 0,
            cur_zone: -1,
            cur_act: -1,
            waypoints: Vec::new(),
            goal: (0, 0),
            goal_kind: 3,
            wp_idx: 0,
            anchor: (0, 0),
            anchor_frame: 0,
            best_px: 0,
            attempt: 0,
            recovery_timer: 0,
            recovery_kind: 0,
            death_x: -100000,
            was_dead: false,
            ride_frames: 0,
            ride_last_dx: 0,
            boss_last_hits: 99,
            boss_fight_x: None,
            ss_target: (0, 0),
            ss_replan: 0,
        }
    }

    fn jump(&mut self, bits: u8, hold: u32) -> u8 {
        // A fresh jump needs a button edge: if B was held last
        // frame, release for one frame first (jump_hold stays
        // armed so the next grounded frame presses).
        if self.prev_bits & B_B != 0 && self.jump_hold == 0 {
            self.jump_hold = hold + 1;
            return bits & !B_B;
        }
        if self.jump_hold == 0 {
            self.jump_hold = hold;
        }
        bits | B_B
    }

    fn finish(&mut self, mut bits: u8) -> u8 {
        if self.jump_hold > 0 {
            self.jump_hold -= 1;
            bits |= B_B;
        }
        // Preserve spring/bounce velocity (guest jump-cut
        // applies to bounce() launches unless held).
        if self.hold_b {
            bits |= B_B;
        }
        self.prev_bits = bits;
        bits
    }

    // Rebuild waypoints/goal for the current act from the
    // placement list. Lampposts mark the intended route;
    // hints cover non-monotone sections (filled from stall
    // diagnostics, dev harness only).
    fn init_act(&mut self, sonic: &Sonic) {
        self.cur_zone = sonic.flow.zone as i32;
        self.cur_act = sonic.flow.act as i32;
        self.waypoints.clear();
        self.wp_idx = 0;
        self.attempt = 0;
        self.recovery_timer = 0;
        self.boss_fight_x = None;
        self.best_px = sonic.player.x_px();
        self.anchor = (sonic.player.x_px(), sonic.player.y_px());
        self.anchor_frame = self.frame;
        let mut signpost: Option<(i32, i32)> = None;
        let mut capsule: Option<(i32, i32)> = None;
        let mut giant: Option<(i32, i32)> = None;
        let mut lamps: Vec<(i32, i32)> = Vec::new();
        for pl in &sonic.placements {
            match pl.id {
                0x0d => {
                    if signpost.is_none() {
                        signpost = Some((pl.x, pl.y));
                    }
                }
                0x3e => {
                    // Two capsule placements (switch + body);
                    // keep the upper one as the stand target.
                    match capsule {
                        None => capsule = Some((pl.x, pl.y)),
                        Some((_, cy)) if pl.y < cy => capsule = Some((pl.x, pl.y)),
                        _ => (),
                    }
                }
                0x4b => {
                    if giant.is_none() {
                        giant = Some((pl.x, pl.y));
                    }
                }
                0x79 => lamps.push((pl.x, pl.y)),
                _ => (),
            }
        }
        lamps.sort();
        // Per-act route hints (x, y) in route order. Only
        // where lamppost order alone misleads (vertical or
        // leftward sections); see PLAN playthrough record.
        let hints: &[(i32, i32)] = match (self.cur_zone, self.cur_act) {
            _ => &[],
        };
        for h in hints {
            self.waypoints.push(*h);
        }
        for l in lamps {
            // Drop lampposts behind the spawn (SBZ3 spawns
            // mid-level; route is rightward overall).
            if l.0 > sonic.player.x_px() - 128 {
                self.waypoints.push(l);
            }
        }
        if self.giant_ring {
            if let Some(g) = giant {
                self.goal = g;
                self.goal_kind = 2;
                self.waypoints.push(g);
                return;
            }
        }
        if let Some(c) = capsule {
            self.goal = c;
            self.goal_kind = 1;
        } else if let Some(s) = signpost {
            self.goal = s;
            self.goal_kind = 0;
        } else if self.cur_zone == 5 && self.cur_act == 2 {
            // SBZ3 exit: final spring row into Final Zone.
            self.goal = (3728, 120);
            self.goal_kind = 3;
        } else if self.cur_zone == 6 {
            // Final Zone slot-22 coords: machine
            // platform (9488,1452); act clear is the
            // $85 defeat sequence, no capsule.
            self.goal = (9488, 1452);
            self.goal_kind = 3;
        } else if let Some(l) = &sonic.level {
            self.goal = (l.width_px() - 64, sonic.player.y_px());
            self.goal_kind = 3;
        }
        self.waypoints.push(self.goal);
    }

    fn target(&mut self, px: i32, py: i32) -> (i32, i32) {
        // Advance past waypoints reached or passed in x
        // (unless the waypoint is far above/below: a route
        // point we still need to climb/drop to).
        while self.wp_idx + 1 < self.waypoints.len() {
            let (wx, wy) = self.waypoints[self.wp_idx];
            let reached = (wx - px).abs() < 56 && (wy - py).abs() < 110;
            // Passed in x (any height: lampposts sit on
            // alternate routes above/below) or left behind.
            let passed = px > wx + 72;
            if reached || passed {
                self.wp_idx += 1;
            } else {
                break;
            }
        }
        if self.wp_idx < self.waypoints.len() {
            self.waypoints[self.wp_idx]
        } else {
            self.goal
        }
    }

    // Highest solid surface in column x between y0..y1
    // (scanning down), or None. Uses the level collision
    // occupancy directly (dev lookahead).
    fn surface_at(sonic: &Sonic, x: i32, y0: i32, y1: i32) -> Option<i32> {
        let level = sonic.level.as_ref()?;
        let mut y = y0;
        while y <= y1 {
            if level.solid_at(x, y, 0) && !level.solid_at(x, y - 8, 0) {
                // Refine to the exact top pixel.
                let mut top = y;
                while top > y0 && level.solid_at(x, top - 1, 0) {
                    top -= 1;
                }
                return Some(top);
            }
            y += 4;
        }
        None
    }

    pub fn decide(&mut self, sonic: &Sonic) -> u8 {
        self.frame += 1;
        let mode = sonic.flow.mode;
        // Non-level modes (full-game continuous runs).
        match mode {
            0 | 11 => return self.finish(0),        // Sega / Presents: wait
            1 => {
                // Title: Start (edge every other frame).
                return self.finish(if self.frame % 2 == 0 { B_S } else { 0 });
            }
            6 => return self.finish(B_B),           // act-clear tally: fast
            7 => return self.finish(if self.frame % 2 == 0 { B_S } else { 0 }),
            5 => return self.decide_special(sonic),
            9 | 10 | 8 => return self.finish(0),    // ending/credits/game over
            _ => (),
        }
        if self.cur_zone != sonic.flow.zone as i32
            || self.cur_act != sonic.flow.act as i32
            || self.waypoints.is_empty()
        {
            self.init_act(sonic);
        }
        let p = &sonic.player;
        let px = p.x_px();
        let py = p.y_px();
        self.hold_b = p.airborne && p.yvel < -0x3c0;
        if px > self.best_px {
            self.best_px = px;
        }
        // Death bookkeeping: repeated deaths near the same x
        // escalate the attempt parameter (jump timing/speed
        // variation in the normal controller).
        if p.dead && !self.was_dead {
            if (px - self.death_x).abs() < 256 {
                self.attempt += 1;
            } else {
                self.attempt = 0;
            }
            self.death_x = px;
            self.recovery_timer = 0;
            self.anchor = (px, py);
            self.anchor_frame = self.frame;
        }
        self.was_dead = p.dead;
        if p.dead {
            return self.finish(0);
        }
        // Title-card phase: gameplay frozen ~198 frames.
        if sonic.act_frames == 0 {
            self.anchor_frame = self.frame;
            return self.finish(0);
        }

        let (tx, ty) = self.target(px, py);
        let dir: i32 = if tx >= px - 8 { 1 } else { -1 };
        let dir_bit = if dir > 0 { B_R } else { B_L };
        let opp_bit = if dir > 0 { B_L } else { B_R };

        // Boss fight takes over inside the arena.
        if let Some(boss) = &sonic.boss {
            if boss.state <= 1 && px > (boss.arena_left >> 8) - 32 {
                let bits = self.decide_boss(sonic, boss, px, py);
                self.anchor = (px, py);
                self.anchor_frame = self.frame;
                return self.finish(bits);
            }
            if boss.state >= 2 && self.goal_kind == 1 {
                // Boss beaten: open the capsule.
                let bits = self.decide_capsule(sonic, px, py);
                self.anchor = (px, py);
                self.anchor_frame = self.frame;
                return self.finish(bits);
            }
        } else if self.goal_kind == 1 && px > self.goal.0 - 640 {
            // Boss object gone (DONE) or never spawned near
            // the capsule: still try the switch.
            let bits = self.decide_capsule(sonic, px, py);
            self.anchor = (px, py);
            self.anchor_frame = self.frame;
            return self.finish(bits);
        }

        // Stall detection: stayed in a 112px box for 300
        // frames (not on a moving platform, not airborne
        // travelling) -> escalating recovery maneuver.
        let on_platform = self.standing_platform(sonic).is_some();
        if (px - self.anchor.0).abs() > 112 || (py - self.anchor.1).abs() > 112 {
            self.anchor = (px, py);
            self.anchor_frame = self.frame;
        }
        if self.recovery_timer == 0
            && self.frame - self.anchor_frame > 300
            && !on_platform
        {
            self.attempt += 1;
            self.recovery_kind = self.attempt % 8;
            self.recovery_timer = 170;
            self.anchor_frame = self.frame;
        }
        if self.recovery_timer > 0 {
            let bits = self.decide_recovery(sonic, px, py, dir_bit, opp_bit);
            return self.finish(bits);
        }

        let bits = self.decide_run(sonic, px, py, tx, ty, dir, dir_bit, opp_bit);
        self.finish(bits)
    }

    fn standing_platform(&self, sonic: &Sonic) -> Option<(u8, i32, i32, i32, i32, i32)> {
        // (id, x, y, dx, dy, width) of the object stood on.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive && o.standing {
                    return Some((o.id, o.x_px(), o.y_px(), o.dx, o.dy, o.width as i32));
                }
            }
        }
        None
    }

    fn decide_recovery(
        &mut self,
        sonic: &Sonic,
        px: i32,
        py: i32,
        dir_bit: u8,
        opp_bit: u8,
    ) -> u8 {
        self.recovery_timer -= 1;
        let t = 170 - self.recovery_timer;
        let p = &sonic.player;
        let grounded = !p.airborne;
        let mut bits: u8 = 0;
        match self.recovery_kind {
            0 => {
                // Back up, run, jump late.
                if t < 55 {
                    bits = opp_bit;
                } else {
                    bits = dir_bit;
                    if t == 115 && grounded {
                        bits = self.jump(bits, 16);
                    }
                }
            }
            1 => {
                // Back up far, roll through, jump.
                if t < 80 {
                    bits = opp_bit;
                } else if t < 110 {
                    bits = dir_bit | B_D;
                } else {
                    bits = dir_bit;
                    if t == 112 && grounded {
                        bits = self.jump(bits, 18);
                    }
                }
            }
            2 => {
                // Wait for a platform/lava cycle, then go.
                if t >= 110 {
                    bits = dir_bit;
                    if t == 140 && grounded {
                        bits = self.jump(bits, 14);
                    }
                }
            }
            3 => {
                // Short hop in place toward target repeatedly
                // (climb steps / ledges).
                bits = dir_bit;
                if grounded && t % 34 == 0 {
                    bits = self.jump(bits, 18);
                }
            }
            4 => {
                // Jump back, steer over in the air.
                if t < 26 {
                    bits = opp_bit;
                    if t == 6 && grounded {
                        bits = self.jump(bits, 16);
                    }
                } else {
                    bits = dir_bit;
                }
            }
            5 => {
                // Crouch-roll launch: down+dir to roll, then
                // jump from the roll at speed.
                if t < 20 {
                    bits = B_D;
                } else {
                    bits = dir_bit | B_D;
                    if t == 95 && grounded {
                        bits = self.jump(dir_bit, 16);
                    }
                }
            }
            6 => {
                // Long wait (moving platform phase), then
                // walk off / jump.
                if t >= 140 {
                    bits = dir_bit;
                    if t == 160 && grounded {
                        bits = self.jump(bits, 12);
                    }
                }
            }
            _ => {
                // Walk slowly (no run-up): precise platforming.
                if t % 3 != 0 {
                    bits = dir_bit;
                }
                if grounded && t % 45 == 20 {
                    bits = self.jump(dir_bit, 10);
                }
            }
        }
        let _ = (px, py);
        bits
    }

    fn decide_run(
        &mut self,
        sonic: &Sonic,
        px: i32,
        py: i32,
        tx: i32,
        ty: i32,
        dir: i32,
        dir_bit: u8,
        opp_bit: u8,
    ) -> u8 {
        let p = &sonic.player;
        let feet = py + p.height as i32;
        let grounded = !p.airborne;
        let speed = p.gsp.abs();
        let vx = p.xvel;

        // --- object scan -----------------------------------
        let mut hazard: Option<(i32, i32, u8)> = None; // nearest enemy/spike ahead
        let mut spring_near = false;
        let mut ring_target: Option<(i32, i32)> = None;
        let mut platform_ahead: Option<(i32, i32, i32)> = None; // x,y,dx
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive {
                    continue;
                }
                let dx = (o.x_px() - px) * dir;
                let dy = o.y_px() - py;
                let enemy = matches!(
                    o.id,
                    0x1f | 0x22 | 0x2b | 0x40 | 0x42 | 0x43 | 0x50 | 0x55
                        | 0x5f | 0x60 | 0x78 | 0x1e | 0x2c | 0x2d | 0x14 | 0x44
                        | 0x20 | 0x23
                );
                if (enemy || o.id == 0x36) && dx > -8 && dx < 150 && dy.abs() < 56 {
                    let better = match hazard {
                        None => true,
                        Some((hx, _, _)) => dx < (hx - px) * dir,
                    };
                    if better {
                        hazard = Some((o.x_px(), o.y_px(), o.id));
                    }
                }
                if o.id == 0x41 && dx > -16 && dx < 28 && dy.abs() < 36 {
                    spring_near = true;
                }
                if (o.id == 0x25 || o.id == 0x37)
                    && dx > 0 && dx < 170 && dy.abs() < 90
                    && (self.giant_ring && p.rings < 64 || o.id == 0x37)
                {
                    if ring_target.is_none() {
                        ring_target = Some((o.x_px(), o.y_px()));
                    }
                }
                let plat = matches!(
                    o.id,
                    0x18 | 0x15 | 0x5a | 0x59 | 0x56 | 0x2f | 0x30 | 0x31
                        | 0x54 | 0x12 | 0x1a
                );
                if plat && dx > 0 && dx < 260 && dy > -160 && dy < 140 {
                    if platform_ahead.is_none() {
                        platform_ahead = Some((o.x_px(), o.y_px(), o.dx));
                    }
                }
            }
        }

        // --- standing on a platform ------------------------
        if grounded {
            if let Some((id, ox, oy, odx, ody, _w)) = self.standing_platform(sonic) {
                let collapsing = id == 0x1a;
                let bridge = id == 0x11;
                if !collapsing && !bridge {
                    self.ride_frames += 1;
                    let moving = odx != 0 || ody != 0;
                    if moving {
                        // Ride toward the target/up; jump off
                        // at the extreme (dx sign flip) or when
                        // the target side is reached.
                        let toward = odx * dir > 0 || ody < 0;
                        // Extreme toward the target: dx flips
                        // from toward-target to away.
                        let flipped = self.ride_last_dx * dir > 0
                            && odx * dir < 0;
                        self.ride_last_dx = odx;
                        // Next platform ahead? Only jump when
                        // it is in reachable range; otherwise
                        // keep riding (phase alignment).
                        let mut next_plat: Option<(i32, i32)> = None;
                        for idx in 0..128 {
                            if let Some(o) = sonic.objects.get(idx) {
                                if o.alive && !o.standing
                                    && matches!(o.id, 0x18 | 0x15 | 0x5a | 0x59 | 0x56 | 0x2f | 0x30 | 0x31 | 0x54 | 0x12)
                                {
                                    let pdx = (o.x_px() - px) * dir;
                                    if pdx > 40 && pdx < 340
                                        && (o.y_px() - py).abs() < 170
                                    {
                                        let better = match next_plat {
                                            None => true,
                                            Some((bx, _)) => pdx < (bx - px) * dir,
                                        };
                                        if better {
                                            next_plat = Some((o.x_px(), o.y_px()));
                                        }
                                    }
                                }
                            }
                        }
                        if let Some((nx, ny)) = next_plat {
                            let pdx = (nx - px) * dir;
                            let reachable = pdx <= 200 && ny <= py + 56;
                            if reachable && (odx * dir >= 0 || flipped)
                                && self.ride_frames > 20
                            {
                                self.ride_frames = 0;
                                return self.jump(dir_bit, 15);
                            }
                            if self.ride_frames > 700 {
                                self.ride_frames = 0;
                                return self.jump(dir_bit, 15);
                            }
                            // Keep riding, centred.
                            if px < ox - 10 {
                                return B_R;
                            }
                            if px > ox + 10 {
                                return B_L;
                            }
                            return 0;
                        }
                        if (flipped && self.ride_frames > 30)
                            || self.ride_frames > 420
                        {
                            self.ride_frames = 0;
                            return self.jump(dir_bit, 16);
                        }
                        if toward {
                            // Stay centred on the platform.
                            if px < ox - 10 {
                                return B_R;
                            }
                            if px > ox + 10 {
                                return B_L;
                            }
                            return 0;
                        }
                        // Moving away/down: wait for the return
                        // unless we can jump to solid ground.
                        if let Some(s) =
                            Self::surface_at(sonic, px + dir * 72, feet - 96, feet + 64)
                        {
                            if s <= feet + 32 {
                                self.ride_frames = 0;
                                return self.jump(dir_bit, 14);
                            }
                        }
                        if px < ox - 10 {
                            return B_R;
                        }
                        if px > ox + 10 {
                            return B_L;
                        }
                        return 0;
                    }
                    // Static platform: treat as ground, but if
                    // the target is well above, jump up.
                    self.ride_frames = 0;
                    if ty < py - 72 && (tx - px).abs() < 200 {
                        return self.jump(dir_bit, 18);
                    }
                    let _ = oy;
                }
            } else {
                self.ride_frames = 0;
                self.ride_last_dx = 0;
            }
        }

        // --- steep slope / loop: keep momentum -------------
        if grounded && p.angle > 24 && p.angle < 232 {
            let mut bits = if p.gsp < 0 { B_L } else { B_R };
            if speed > 0x380 {
                bits |= B_D; // roll
            }
            return bits;
        }

        // --- floor profile ahead ---------------------------
        // Surfaces at increasing distances; None = drop of
        // more than the scan depth (pit / lower route).
        let prof = |d: i32| -> Option<i32> {
            Self::surface_at(sonic, px + dir * d, feet - 176, feet + 208)
        };
        let s24 = prof(24);
        let s48 = prof(48);
        let s80 = prof(80);
        let wall_ahead = match &sonic.level {
            Some(level) => {
                let d = if dir > 0 {
                    level.wall_dist_right(px + 9, py, 0)
                } else {
                    level.wall_dist_left(px - 9, py, 0)
                };
                d >= 0 && d <= 16
            }
            None => false,
        };
        // Step-up: surface ahead much higher than feet.
        let step_up = match s24 {
            Some(s) => feet - s,
            None => 0,
        };
        // Gap: floor falls away within the next ~48px.
        let gap = match (s24, s48) {
            (None, _) => true,
            (Some(a), None) => a > feet + 40,
            (Some(a), Some(b)) => a > feet + 56 && b > feet + 56,
        };
        let landing_beyond = match s80 {
            Some(s) => s <= feet + 96,
            None => false,
        };

        if grounded {
            // Giant-ring mode: detour up to a ring line.
            if let Some((rx, ry)) = ring_target {
                if ry < py - 28 && (rx - px) * dir > 8 && (rx - px) * dir < 90
                    && !spring_near
                {
                    return self.jump(dir_bit, 14);
                }
            }
            // Wall / step up: jump early enough that the arc
            // clears the step top before reaching its face.
            // Rise time for height h: 6.5t - 0.109t^2 = h.
            if !spring_near {
                let speed_px = (speed as f64 / 256.0).max(1.2);
                let mut jump_now = false;
                let mut tall = false;
                for d in [24, 40, 56, 72, 88, 104, 120] {
                    if let Some(surf) = prof(d) {
                        let h = feet - surf;
                        if h > 24 && h <= 104 {
                            // Solid step (not an overhead
                            // platform): column filled at
                            // feet-16.
                            let filled = match &sonic.level {
                                Some(l) => l.solid_at(px + dir * d, feet - 16, 0),
                                None => false,
                            };
                            if filled {
                                let disc = (42.25 - 0.4375 * h as f64).max(0.0);
                                let rise_t = (6.5 - disc.sqrt()) / 0.21875;
                                if (d as f64) <= speed_px * rise_t + 22.0 {
                                    jump_now = true;
                                    tall = h > 48;
                                }
                                break;
                            }
                        }
                    }
                }
                if wall_ahead && step_up > 104 {
                    // Too tall to jump: keep running into it
                    // only if a spring/platform is the route;
                    // recovery will vary the approach.
                    jump_now = speed < 0x200;
                    tall = true;
                }
                if jump_now {
                    return self.jump(dir_bit, if tall { 18 } else { 12 });
                }
            }
            // Hazard ahead.
            if let Some((hx, hy, hid)) = hazard {
                let hdx = (hx - px) * dir;
                let spikes = hid == 0x36 || hid == 0x44;
                if spikes {
                    // Jump over floor spikes; never jump into
                    // ceiling spikes (hy well above).
                    if hy > py - 10 && hdx > 6 && hdx < 52 && !spring_near {
                        return self.jump(dir_bit, if speed > 0x400 { 8 } else { 13 });
                    }
                } else if !p.rolling {
                    if speed >= 0x340 && hy > py - 24 {
                        // Roll through ground enemies.
                        return dir_bit | B_D;
                    }
                    if hdx > 10 && hdx < 64 && !spring_near {
                        // Jump onto/over the enemy; timing
                        // varies with attempt after deaths.
                        let early = 64 - (self.attempt as i32 % 4) * 10;
                        if hdx < early {
                            return self.jump(dir_bit, 13);
                        }
                    }
                }
            }
            // Approaching a gap at speed with a landing
            // beyond: jump before the edge (arc clears the
            // far lip instead of hitting its face).
            if !gap && speed >= 0x380 && !spring_near {
                let s48_drop = match s48 {
                    None => true,
                    Some(b) => b > feet + 56,
                };
                let land = match s80 {
                    Some(surf) => surf <= feet + 32,
                    None => false,
                };
                if s48_drop && land {
                    return self.jump(dir_bit, 14);
                }
            }
            // Gap / pit edge.
            if gap && !spring_near {
                // A platform may be coming: wait at the edge
                // if there is no landing and a platform is
                // nearby but not yet in jump range.
                if !landing_beyond {
                    if let Some((plx, ply, _)) = platform_ahead {
                        let pdx = (plx - px) * dir;
                        if pdx > 96 && pdx < 300 && ply > py - 140 {
                            // Brake and wait, back from edge.
                            if speed > 0x120 {
                                return opp_bit;
                            }
                            if match s24 { None => true, Some(a) => a > feet + 40 }
                                && self.frame % 2 == 0
                            {
                                return opp_bit;
                            }
                            return 0;
                        }
                        if pdx >= 24 && pdx <= 96 && ply < py + 90 {
                            return self.jump(dir_bit, 15);
                        }
                    }
                }
                // Jump at the edge; earlier when slow, later
                // (run off) when very fast with a landing.
                let edge_close = match s24 {
                    None => true,
                    Some(a) => a > feet + 40,
                };
                // Moving spike log / hazard in the jump arc
                // beyond the edge: wait for it to clear
                // (phase timing) instead of jumping into it.
                if edge_close && self.attempt % 3 != 2 {
                    for idx in 0..128 {
                        if let Some(o) = sonic.objects.get(idx) {
                            if o.alive && (o.id == 0x44 || o.id == 0x36) {
                                let hdx = (o.x_px() - px) * dir;
                                if hdx > 24 && hdx < 210
                                    && (o.y_px() - py).abs() < 72
                                {
                                    if speed > 0x120 {
                                        return opp_bit;
                                    }
                                    if self.frame % 2 == 0 {
                                        return opp_bit;
                                    }
                                    return 0;
                                }
                            }
                        }
                    }
                }
                if edge_close {
                    if speed > 0x580 && landing_beyond && self.attempt % 2 == 0 {
                        // Carry momentum across.
                        return dir_bit;
                    }
                    return self.jump(dir_bit, 16);
                }
                // Approaching the edge: keep running.
                return dir_bit;
            }
            // Target well above and close: jump up.
            if ty < py - 88 && (tx - px).abs() < 160 && speed < 0x300 {
                return self.jump(dir_bit, 18);
            }
            // Roll downhill for speed / through enemies.
            if speed > 0x480 && hazard.is_some() {
                return dir_bit | B_D;
            }
            // Attempt-based speed cap: after deaths/stalls,
            // approach obstacles slower (more reaction time).
            let cap = match self.attempt % 4 {
                1 => 0x4c0,
                2 => 0x3c0,
                3 => 0x540,
                _ => 0x700,
            };
            if speed > cap && p.angle < 12 {
                return opp_bit; // skid brake
            }
            return dir_bit;
        }

        // --- airborne --------------------------------------
        // Steer toward the target; brake if overshooting a
        // platform/landing or flying into a wall/hazard.
        let mut bits: u8 = dir_bit;
        if p.underwater && p.yvel > 0x80 {
            // Floaty jump: holding B does nothing airborne,
            // but keep steering for the exit slope.
            bits = dir_bit;
        }
        // Landing control: if a platform is below-ahead and
        // we are past its centre moving fast, brake.
        if let Some((plx, ply, _)) = platform_ahead {
            if ply > py && ply < py + 160 {
                // Desired vx toward platform centre.
                let rel = plx - px;
                let want = (rel * 16).clamp(-0x480, 0x480);
                if vx < want - 0x60 {
                    bits = B_R;
                } else if vx > want + 0x60 {
                    bits = B_L;
                } else {
                    bits = 0;
                }
                if p.yvel < -0x3c0 {
                    bits |= B_B;
                }
            }
        }
        // Avoid spikes (REV00: spike hurt ignores hurt
        // invincibility, so a second contact kills): steer
        // away whenever close, rising or falling.
        if let Some((hx, hy, hid)) = hazard {
            let spikes = hid == 0x36 || hid == 0x44;
            if spikes && p.yvel > -0x400
                && (hx - px).abs() < 52 && (hy - py).abs() < 64
            {
                // Falling/level near spikes: if momentum
                // carries us past, steer through; else away.
                if p.yvel > 0 && vx.abs() > 0x280 {
                    bits = if vx > 0 { B_R } else { B_L };
                } else {
                    bits = if px < hx { B_L } else { B_R };
                }
            } else if p.yvel > 0x180 && hy > py && (hx - px).abs() < 26 && !p.rolling {
                bits = if px < hx { B_L } else { B_R };
            }
        }
        // Spring/bounce launch: the guest's bounce() sets
        // jumping, so the variable-jump cut caps rise at
        // -0x400 unless a button is held. Hold B while
        // rising fast to preserve spring velocity.
        if p.yvel < -0x3c0 {
            bits |= B_B;
        }
        bits
    }

    // Capsule switch: stand on top centre after the boss.
    fn decide_capsule(&mut self, sonic: &Sonic, px: i32, py: i32) -> u8 {
        let (cx, cy) = self.goal;
        let p = &sonic.player;
        if p.airborne {
            if px < cx - 6 {
                return B_R;
            }
            if px > cx + 6 {
                return B_L;
            }
            return 0;
        }
        // On top already (feet near capsule top)?
        let feet = py + p.height as i32;
        if (px - cx).abs() < 20 && feet < cy - 8 {
            return 0; // standing_on triggers opening
        }
        if (px - cx).abs() > 44 {
            return if px < cx { B_R } else { B_L };
        }
        // Beside the capsule: jump up and steer onto the top.
        let dir_bit = if px <= cx { B_R } else { B_L };
        self.jump(dir_bit, 16)
    }

    // Boss routines (v169 batch 4b prediction model).
    // Guest boss behaviour is ROM-proven (batch 2/3):
    // counted hit needs curl/invincibility, bounce is
    // vx,vy = (-v)>>1 on pre-hit velocities, body touch
    // is gated off during invuln, hazard boxes are
    // per-attachment React boxes. Prediction therefore:
    // GHZ pendulum stepped exactly as zones.rs (angle
    // word/vel/dir, chain->32, dist->96), MZ every $74
    // flame extrapolated (stationary carpet included),
    // SYZ/SLZ/FZ triangle swing with the evidenced box.
    // A jump is only taken when the simulated arc meets
    // the body (32 x 35 box) at vy >= -1.5px/f (apex or
    // falling, so the halved bounce goes up/flat, never
    // slammed down) AND the post-bounce arc (vx,vy
    // negated+halved, steering away) clears every
    // hazard box for 44 frames. Rising-fast contact is
    // rejected: it bounces downward into the hazard.
    fn decide_boss(
        &mut self,
        sonic: &Sonic,
        boss: &sonic1::zones::Boss,
        px: i32,
        py: i32,
    ) -> u8 {
        let p = &sonic.player;
        let bx = boss.x >> 8;
        let by = boss.y >> 8;
        let zone = boss.zone;
        if boss.hits_left as i32 != self.boss_last_hits {
            self.boss_last_hits = boss.hits_left as i32;
        }
        // LZ chase: no hits needed; run the route to the
        // capsule (boss self-defeats on its timer).
        if zone == 3 {
            let (cx, cy) = self.goal;
            let dir = if cx >= px { 1 } else { -1 };
            let dir_bit = if dir > 0 { B_R } else { B_L };
            if !p.airborne && cy < py - 60 && (cx - px).abs() < 220 {
                return self.jump(dir_bit, 16);
            }
            return dir_bit;
        }
        // Predicted boss position t frames ahead.
        let boss_at = |t: i32| -> (f64, f64) {
            let (mut x, mut y) = (bx as f64, by as f64);
            match zone {
                0 | 2 => {
                    // Hover 1px/f, flip at arena +-64.
                    let mut phase = boss.phase;
                    for _ in 0..t {
                        if phase == 0 {
                            x -= 1.0;
                            if x <= ((boss.arena_left >> 8) + 64) as f64 {
                                phase = 1;
                            }
                        } else {
                            x += 1.0;
                            if x >= ((boss.arena_right >> 8) - 64) as f64 {
                                phase = 0;
                            }
                        }
                    }
                    let timer = boss.timer as i32 + t;
                    y = (boss.base_y >> 8) as f64 - 96.0
                        + (((timer / 8) % 16) - 8) as f64 * 0.5;
                }
                1 => {
                    // MZ: move phases xvel -+2 (frozen while
                    // invuln>=24), wait phases xvel 0; y
                    // settles to 556. Approximate with the
                    // current velocity, clamped to bounds.
                    let vx = if boss.invuln_timer >= 24 {
                        0.0
                    } else {
                        boss.xvel as f64 / 256.0
                    };
                    x = (x + vx * t as f64).clamp(6192.0, 6416.0);
                    y += (boss.yvel as f64 / 256.0) * t as f64
                        - 0.0078 * (t * t) as f64;
                    if boss.phase % 2 == 1 {
                        y = y.clamp(520.0, 592.0);
                    }
                }
                4 => {
                    // SLZ drifts toward the player 160/256.
                    let step = 160.0 / 256.0;
                    if bx < px {
                        x += step * t as f64;
                    } else if bx > px {
                        x -= step * t as f64;
                    }
                    let timer = boss.timer as i32 + t;
                    y = (boss.base_y >> 8) as f64 - 128.0
                        + (((timer / 10) % 12) - 6) as f64 * 0.5;
                }
                _ => {
                    // FZ strafe 320/256 px/f, flip +-56.
                    let mut phase = boss.phase;
                    for _ in 0..t {
                        if phase == 0 {
                            x -= 1.25;
                            if x <= ((boss.arena_left >> 8) + 56) as f64 {
                                phase = 1;
                            }
                        } else {
                            x += 1.25;
                            if x >= ((boss.arena_right >> 8) - 56) as f64 {
                                phase = 0;
                            }
                        }
                    }
                    y = (boss.base_y >> 8) as f64 - 104.0;
                }
            }
            (x, y)
        };
        // Predicted hazard boxes t frames ahead:
        // (x, y, halfw, halfh) px. Overlap (React,
        // inclusive): |dx|<=halfw+8, |dy|<=halfh+h-3.
        let hazards_at = |t: i32| -> Vec<(f64, f64, f64, f64)> {
            let mut out: Vec<(f64, f64, f64, f64)> = Vec::new();
            let (fbx, fby) = boss_at(t);
            match zone {
                0 => {
                    // GHZ pendulum stepped exactly.
                    let (mut ang, mut vel, mut dir) =
                        (boss.pend_angle, boss.pend_vel, boss.pend_dir);
                    let (mut chain, mut dist) = (boss.chain_len, boss.ball_dist);
                    for _ in 0..t {
                        if chain < 32 {
                            chain += 1;
                        }
                        if dist < 96 {
                            dist += 1;
                        }
                        if chain >= 32 {
                            vel += 8 * dir;
                            if vel >= 0x200 {
                                vel = 0x200;
                                dir = -1;
                            } else if vel <= -0x200 {
                                vel = -0x200;
                                dir = 1;
                            }
                            ang += vel;
                        }
                    }
                    let a = ((ang >> 8) & 0xFF) as u8;
                    let hx = fbx
                        + dist as f64
                            * sonic1::player::cos256(a) as f64
                            / 256.0;
                    let hy = fby + chain as f64
                        + dist as f64
                            * sonic1::player::sin256(a) as f64
                            / 256.0;
                    out.push((hx, hy, 20.0, 20.0));
                }
                1 => {
                    // Every $74 flame: stationary carpet
                    // stays, spreaders run at xvel, falling
                    // flames accelerate, hover turns
                    // hazardous when its timer underflows.
                    for f in &boss.flames {
                        let hazardous = match f.state {
                            sonic1::zones::FLAME_HOVER => {
                                f.timer as i32 - t < 0
                            }
                            sonic1::zones::FLAME_EXPIRE => false,
                            _ => true,
                        };
                        if !hazardous {
                            continue;
                        }
                        let fx = (f.x >> 8) as f64
                            + f.xvel as f64 / 256.0 * t as f64;
                        let fy = if f.state == sonic1::zones::FLAME_HOVER {
                            let fall = (t - f.timer as i32).max(0) as f64;
                            (f.y >> 8) as f64 + 0.047 * fall * fall
                        } else if f.state
                            == sonic1::zones::FLAME_STATIONARY
                        {
                            (f.y >> 8) as f64
                        } else {
                            (f.y >> 8) as f64
                                + f.yvel as f64 / 256.0 * t as f64
                                + 0.047 * (t * t) as f64
                        };
                        if fy < 760.0 {
                            out.push((fx, fy, 8.0, 8.0));
                        }
                    }
                }
                _ => {
                    // SYZ spike 4x16 / SLZ+FZ 8x8 on the
                    // generic triangle swing (guest state).
                    let a = (boss.swing_angle as i32 + 2 * t) & 0xFF;
                    let s = if a < 64 {
                        a * 4
                    } else if a < 192 {
                        512 - a * 4
                    } else {
                        a * 4 - 1024
                    };
                    let hx = fbx + s as f64 * 56.0 / 512.0;
                    let hy = fby + 56.0 - s.abs() as f64 * 24.0 / 256.0;
                    let (hw, hh) = if zone == 2 {
                        (4.0, 16.0)
                    } else {
                        (8.0, 8.0)
                    };
                    out.push((hx, hy, hw, hh));
                }
            }
            out
        };
        let hazard_hit = |sx: f64, sy: f64, t: i32, margin: f64| -> bool {
            let h = 14.0; // curled obHeight
            for (hx, hy, hw, hh) in hazards_at(t) {
                if (sx - hx).abs() <= hw + 8.0 + margin
                    && (sy - hy).abs() <= hh + h - 3.0 + margin
                {
                    return true;
                }
            }
            false
        };
        let (hx, hy) = boss.hazard_pos();
        let (hx, _hy) = (hx >> 8, hy >> 8);
        // Fight zone: median arena column whose surface is
        // near base_y (ground level; avoids platforms over
        // the arena, e.g. Final Zone).
        if self.boss_fight_x.is_none() {
            let base_y = boss.base_y >> 8;
            let mut cols: Vec<i32> = Vec::new();
            let mut x = (boss.arena_left >> 8) + 40;
            while x < (boss.arena_right >> 8) - 40 {
                if let Some(surf) = Self::surface_at(sonic, x, by - 32, base_y + 160) {
                    if (surf - base_y).abs() <= 32 {
                        cols.push(x);
                    }
                }
                x += 16;
            }
            self.boss_fight_x = Some(if cols.is_empty() {
                (boss.arena_left + boss.arena_right) >> 9
            } else {
                cols[cols.len() / 2]
            });
        }
        let fight_x = self.boss_fight_x.unwrap_or(bx);
        // ENTER phase: never jump (touch/hazard activate
        // the frame FIGHT starts); take a safe position.
        if boss.state == 0 {
            if p.airborne {
                return if px < bx { B_L } else { B_R };
            }
            let safe = fight_x;
            if px < safe - 10 {
                return B_R;
            }
            if px > safe + 10 {
                return B_L;
            }
            return 0;
        }
        if p.airborne {
            // Uncurled launch (spring/seesaw/hurt): body
            // touch hurts, so clear the body as well as
            // the hazard.
            let uncurled = p.height > 14 && p.invincible_timer == 0;
            if uncurled && (bx - px).abs() < 64 && (by - py).abs() < 72 {
                return if px < bx { B_L } else { B_R };
            }
            // Just landed a hit (invuln running): the
            // halved bounce is weak; steer away from the
            // boss/hazard until grounded so the fall does
            // not land on the attachment or flame carpet.
            if boss.invuln_timer > 4 {
                if hazard_hit(px as f64, py as f64, 6, 16.0) {
                    return if px < hx { B_L } else { B_R };
                }
                return if px < bx { B_L } else { B_R };
            }
            if hazard_hit(px as f64, py as f64, 6, 12.0) {
                return if px < hx { B_L } else { B_R };
            }
            if px < bx - 8 {
                return B_R;
            }
            if px > bx + 8 {
                return B_L;
            }
            return 0;
        }
        // Ring safety: with no rings, grab a scattered ring
        // in the arena before engaging again (but never
        // stand in a hazard box to do it).
        if p.rings == 0 && !hazard_hit(px as f64, py as f64, 4, 8.0) {
            for idx in 0..128 {
                if let Some(o) = sonic.objects.get(idx) {
                    if o.alive && (o.id == 0x37 || o.id == 0x25)
                        && (o.x_px() - px).abs() < 150
                        && (o.y_px() - py).abs() < 80
                    {
                        if o.x_px() < px - 8 {
                            return B_L;
                        }
                        if o.x_px() > px + 8 {
                            return B_R;
                        }
                    }
                }
            }
        }
        // Above the boss (platform over the arena): drop
        // back to ground level away from the hazard; hits
        // come from below.
        if py < by - 48 {
            let safe = fight_x;
            if hazard_hit(px as f64, py as f64, 6, 12.0) {
                return if px < hx { B_L } else { B_R };
            }
            return if px > safe { B_L } else { B_R };
        }
        // Grounded: evaluate a jump now, steering toward
        // the boss in the air. Require body contact at
        // apex/falling (bounce clears upward) and a
        // hazard-free post-bounce arc.
        let mut good = false;
        if boss.invuln_timer == 0 && py > by {
            let mut sx = px as f64;
            let mut sy = py as f64;
            let mut vy = -6.5f64;
            let mut vx = (p.gsp as f64 / 256.0).clamp(-4.5, 4.5);
            let mut t = 0;
            while t < 64 {
                // Air steer toward predicted boss x.
                let (fbx, fby) = boss_at(t);
                if sx < fbx - 4.0 {
                    vx = (vx + 0.09375).min(6.0);
                } else if sx > fbx + 4.0 {
                    vx = (vx - 0.09375).max(-6.0);
                }
                sx += vx;
                sy += vy;
                vy += 0.21875;
                t += 1;
                if hazard_hit(sx, sy, t, 2.0) {
                    break; // hazard first: hurt, no hit
                }
                let body = (sx - fbx).abs() <= 32.0
                    && (sy - fby).abs() <= 35.0;
                if body {
                    if vy < -1.5 {
                        break; // rising hit: bounce slams down
                    }
                    // Post-bounce: vx,vy negated+halved,
                    // steer away, gravity; must clear all
                    // hazard boxes until back at ground.
                    let (mut qx, mut qy) = (sx, sy);
                    let (mut qvx, mut qvy) = (-vx / 2.0, -vy / 2.0);
                    let away = if sx < fbx { -1.0 } else { 1.0 };
                    let mut clear = true;
                    let mut u = 0;
                    while u < 48 {
                        qvx = (qvx + away * 0.09375).clamp(-6.0, 6.0);
                        qx += qvx;
                        qy += qvy;
                        qvy += 0.21875;
                        u += 1;
                        if hazard_hit(qx, qy, t + u, 2.0) {
                            clear = false;
                            break;
                        }
                        if qvy > 0.0 && qy >= py as f64 {
                            break;
                        }
                    }
                    good = clear;
                    break;
                }
                if vy > 0.0 && sy > py as f64 {
                    break;
                }
            }
        }
        if good {
            let bits = if bx > px + 16 {
                B_R
            } else if bx < px - 16 {
                B_L
            } else {
                0
            };
            return self.jump(bits, 16);
        }
        // Positioning: shadow the boss at a safe offset on
        // the side away from the hazard, fleeing any
        // hazard box (incl. MZ flame carpet) underfoot.
        if hazard_hit(px as f64, py as f64, 8, 14.0) {
            // Flee toward the arena side with more room.
            let left_room = px - (boss.arena_left >> 8);
            let right_room = (boss.arena_right >> 8) - px;
            return if hx <= px {
                if right_room > 48 { B_R } else { B_L }
            } else if left_room > 48 {
                B_L
            } else {
                B_R
            };
        }
        let boss_vx: i32 = match zone {
            1 => (boss.xvel >> 8).clamp(-2, 2),
            4 => if bx < px { 1 } else { -1 },
            _ => if boss.phase == 0 { -1 } else { 1 },
        };
        let side = if hx < bx { 1 } else { -1 };
        let target = (bx + side * 72 - boss_vx * 24)
            .clamp(fight_x - 224, fight_x + 224);
        if px < target - 10 {
            return B_R;
        }
        if px > target + 10 {
            return B_L;
        }
        0
    }

    // Special stage: BFS over the maze grid to the emerald
    // (avoiding GOAL cells), then steer in screen space:
    // gravity direction rotates with the maze, left/right
    // steer screen-horizontal, jump pushes screen-up.
    fn decide_special(&mut self, sonic: &Sonic) -> u8 {
        let ss = match &sonic.special {
            Some(s) => s,
            None => return self.finish(0),
        };
        let (pxf, pyf) = ss.player_pos();
        let (px, py) = (pxf >> 8, pyf >> 8);
        let cell = (
            (px - 736).div_euclid(24),
            (py - 688).div_euclid(24),
        );
        if self.frame >= self.ss_replan {
            self.ss_replan = self.frame + 45;
            self.ss_target = Self::ss_bfs(ss.grid(), cell);
        }
        let (tcx, tcy) = self.ss_target;
        let target = (736 + tcx * 24 + 12, 688 + tcy * 24 + 12);
        let dx = target.0 - px;
        let dy = target.1 - py;
        // Screen-space axes in maze coords: down=(sin,cos),
        // right=(cos,-sin) for maze angle a.
        let a = ss.angle();
        let (s, c) = (
            sonic1::special::ss_sin(a) as f64 / 256.0,
            sonic1::special::ss_cos(a) as f64 / 256.0,
        );
        // Desired direction projected on screen right/down.
        let want_right = dx as f64 * c - dy as f64 * s;
        let want_down = dx as f64 * s + dy as f64 * c;
        let (vx, vy) = ss.player_vel();
        let vel_right = vx as f64 / 256.0 * c - vy as f64 / 256.0 * s;
        // PD steering: desired screen-right velocity
        // proportional to target offset, capped (damping
        // prevents bumper-speed overshoot into GOAL).
        let want_vel = (want_right * 0.045).clamp(-2.6, 2.6);
        let mut bits: u8 = 0;
        if vel_right < want_vel - 0.25 {
            bits |= B_R;
        } else if vel_right > want_vel + 0.25 {
            bits |= B_L;
        }
        // Jump when the target is screen-up and grounded.
        if want_down < -26.0 && ss.grounded() {
            bits |= B_B;
        }
        self.finish(bits)
    }

    // BFS from cell to the emerald; returns the next cell
    // on the path (a few cells ahead for smoother steering).
    // Solid = wall ids; GOAL treated as solid (avoid).
    fn ss_bfs(grid: &[u8], start: (i32, i32)) -> (i32, i32) {
        let solid = |id: u8| -> bool {
            if id > 0x4e {
                return false;
            }
            // Glass (breakable) and bumpers are passable
            // routes; walls/UP/DOWN/R/GOAL are solid.
            !matches!(id, 0x00 | 0x25 | 0x28 | 0x2d..=0x30 | 0x3a..=0x41 | 0x42..=0x4a)
        };
        let idx = |x: i32, y: i32| (y * 64 + x) as usize;
        let mut prev = vec![-1i32; 64 * 64];
        let mut queue: Vec<(i32, i32)> = Vec::new();
        let (sx, sy) = (start.0.clamp(0, 63), start.1.clamp(0, 63));
        prev[idx(sx, sy)] = idx(sx, sy) as i32;
        queue.push((sx, sy));
        let mut head = 0;
        let mut found: Option<(i32, i32)> = None;
        while head < queue.len() {
            let (x, y) = queue[head];
            head += 1;
            let id = grid[idx(x, y)];
            if (0x3b..=0x40).contains(&id) {
                found = Some((x, y));
                break;
            }
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if nx < 0 || ny < 0 || nx >= 64 || ny >= 64 {
                    continue;
                }
                if prev[idx(nx, ny)] >= 0 {
                    continue;
                }
                if solid(grid[idx(nx, ny)]) {
                    continue;
                }
                // Avoid brushing GOAL cells (radius contact
                // ejects without the emerald).
                let mut near_goal = false;
                for (gx, gy) in [(nx + 1, ny), (nx - 1, ny), (nx, ny + 1), (nx, ny - 1)] {
                    if gx >= 0 && gy >= 0 && gx < 64 && gy < 64
                        && grid[idx(gx, gy)] == 0x27
                    {
                        near_goal = true;
                    }
                }
                if near_goal && !(0x3b..=0x40).contains(&grid[idx(nx, ny)]) {
                    continue;
                }
                prev[idx(nx, ny)] = idx(x, y) as i32;
                queue.push((nx, ny));
            }
        }
        match found {
            None => start,
            Some(mut cur) => {
                // Walk back to ~4 cells ahead of start.
                let mut path: Vec<(i32, i32)> = Vec::new();
                loop {
                    path.push(cur);
                    let p = prev[idx(cur.0, cur.1)];
                    if p == idx(cur.0, cur.1) as i32 || p < 0 {
                        break;
                    }
                    cur = (p % 64, p / 64);
                }
                path.reverse();
                let k = (path.len() - 1).min(4);
                path[k]
            }
        }
    }
}

pub fn format_rle(bits_seq: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < bits_seq.len() {
        let b = bits_seq[i];
        let mut n = 1;
        while i + n < bits_seq.len() && bits_seq[i + n] == b {
            n += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(&format!("{}:{}", b, n));
        i += n;
    }
    out
}

pub fn parse_rle(spec: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let mut it = part.split(':');
        let b: u8 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let n: usize = it.next().and_then(|v| v.parse().ok()).unwrap_or(1);
        for _ in 0..n {
            out.push(b);
        }
    }
    out
}

fn apply_warp(sonic: &mut Sonic, wx: i32, wy: i32) {
    sonic.player.x = wx << 8;
    sonic.player.y = wy << 8;
    sonic.player.xvel = 0;
    sonic.player.yvel = 0;
    sonic.player.gsp = 0;
    sonic.player.angle = 0;
    sonic.player.airborne = true;
    sonic.player.jumping = false;
    sonic.player.rolling = false;
    sonic.camera.x = (wx - 160).max(0);
    sonic.camera.y = (wy - 112).max(0);
    println!("sonic-dev: warped player to ({wx},{wy})");
}


// v16 dev-only per-frame micro-search: beam/BFS over pad
// alphabet from a cloned guest state (prefix replay), for
// needle crossings segment macros cannot express. Pad bits
// only; records are prefix+suffix and replay-verified.
#[cfg(feature = "dev-tools")]
fn run_micro(args: &Args, mut sonic: Sonic) {
    let (tx, ty, tr) = args.plan_target.unwrap_or((1800, 1150, 200));
    sonic.dev_fast = true;
    let mut pre: Vec<u8> = Vec::new();
    while sonic.act_frames == 0 && sonic.flow.mode == 4 && pre.len() < 400 {
        apply_bits(&mut sonic, 0);
        sonic.tick();
        pre.push(0);
    }
    let mut prefix: Vec<u8> = Vec::new();
    if !args.plan_prefix.is_empty() {
        let text = std::fs::read_to_string(&args.plan_prefix).unwrap_or_default();
        prefix = parse_rle(&text);
        for bits in prefix.iter().skip(pre.len()) {
            apply_bits(&mut sonic, *bits);
            sonic.tick();
        }
    }
    if let Some((wx, wy)) = args.warp {
        apply_warp(&mut sonic, wx, wy);
    }
    let root_inputs = if prefix.is_empty() { pre.clone() } else { prefix.clone() };
    println!(
        "micro: prefix {} player ({},{}) rings {} target ({},{},{}) beam {} depth {} seed {}",
        root_inputs.len(), sonic.player.x_px(), sonic.player.y_px(),
        sonic.player.rings, tx, ty, tr, args.plan_beam, args.micro_depth, args.plan_seed
    );
    // Strip ROM/level for cheap clones; restore per tick.
    let mut rom = std::mem::take(&mut sonic.rom);
    sonic.dev_strip_level = true;
    let mut shared_level = sonic.level.take();
    let pristine_level = shared_level.clone();
    let lvl_state = |l: &Option<sonic1::level::Level>| match l {
        Some(l) => (l.loop_swapped.clone(),
            [l.boundary_left, l.boundary_right, l.boundary_top, l.boundary_bottom],
            l.water_level, l.has_water),
        None => (Vec::new(), [0; 4], 0, false),
    };
    struct Node {
        parent: i32,
        bits: u8,
        sonic: Option<Box<Sonic>>,
        lvl: (Vec<bool>, [i32; 4], i32, bool),
        score: i64,
    }
    let score_of = |s: &Sonic, seed: u64| -> i64 {
        let (x, y) = (s.player.x_px() as i64, s.player.y_px() as i64);
        let vx = s.player.xvel as i64;
        let vy = s.player.yvel as i64;
        let mut sc = x * 8 - (y - ty as i64).abs() * 2;
        // East of the gate wall, low: the objective region.
        if x > 1600 && y > 1024 { sc += 4000 + (x - 1600) * 8; }
        if x > 1700 && y > 1000 { sc += 2000; }
        // Needle approach: falling fast eastbound near the
        // floor-1024 plane.
        if y > 900 && y < 1060 && vy > 0 { sc += vy / 2; }
        if vx > 0 { sc += vx / 4; }
        if s.player.rings > 0 { sc += 200; }
        if seed == 1 { sc = x * 8 - (y - 1030).abs() * 4 + if vy > 0 { vy } else { 0 }; }
        if seed == 2 { sc = x * 4 - (y - ty as i64).abs() + vx / 2; }
        if seed == 3 { sc = x * 8 + y * 2; } // low route
        if seed == 4 { sc = x * 8 - y * 2; } // upper route
        if seed >= 10 {
            // v17 generic route target: distance to
            // (tx,ty), eastward progress, rings kept.
            // seed 11 weights x heavily (east corridor),
            // seed 12 weights y heavily (climb/drop).
            let dx = (x - tx as i64).abs();
            let dy = (y - ty as i64).abs();
            sc = match seed {
                11 => x * 8 - dy * 4,
                12 => -dx * 2 - dy * 8,
                13 => -x * 8 - dy * 4, // westward route
                _ => -dx * 4 - dy * 4,
            };
            if vx > 0 && seed != 13 { sc += vx / 8; }
            if vx < 0 && seed == 13 { sc -= vx / 8; }
            if s.player.rings > 0 { sc += 300; }
        }
        sc
    };
    let root_lvl = lvl_state(&shared_level);
    let mut nodes: Vec<Node> = vec![Node {
        parent: -1, bits: 0,
        sonic: Some(Box::new(sonic.clone())),
        lvl: root_lvl, score: score_of(&sonic, args.plan_seed),
    }];
    let mut layer: Vec<usize> = vec![0];
    let alphabet: [u8; 11] = [8, 0, 4, 40, 36, 32, 2, 10, 6, 9, 5];
    let beam = args.plan_beam.max(16);
    let t0 = std::time::Instant::now();
    let mut best: (i64, usize) = (i64::MIN, 0);
    let mut goal: Option<usize> = None;
    let mut generated: u64 = 0;
    for depth in 0..args.micro_depth {
        if t0.elapsed().as_secs() > args.plan_wall { break; }
        let mut cand: Vec<usize> = Vec::new();
        let mut seen: std::collections::HashMap<(i32,i32,i32,i32,i32,u8,u8,u16,i32,i32), i64> =
            std::collections::HashMap::new();
        for &nid in &layer {
            let parent = match nodes[nid].sonic.take() { Some(s) => *s, None => continue };
            let plvl = nodes[nid].lvl.clone();
            for &bits in &alphabet {
                let mut st = parent.clone();
                st.rom = std::mem::take(&mut rom);
                if let Some(l) = &mut shared_level {
                    l.loop_swapped = plvl.0.clone();
                    l.boundary_left = plvl.1[0]; l.boundary_right = plvl.1[1];
                    l.boundary_top = plvl.1[2]; l.boundary_bottom = plvl.1[3];
                    l.water_level = plvl.2; l.has_water = plvl.3;
                }
                st.level = shared_level.take();
                apply_bits(&mut st, bits);
                st.tick();
                rom = std::mem::take(&mut st.rom);
                let child_lvl = match st.level.take() {
                    Some(l) => { let f = lvl_state(&Some(l.clone())); shared_level = Some(l); f }
                    None => { shared_level = pristine_level.clone(); plvl.clone() }
                };
                generated += 1;
                let (x, y) = (st.player.x_px(), st.player.y_px());
                if st.player.dead || st.flow.mode != 4 { continue; }
                if args.plan_seed >= 10 {
                    if x < 0 || x > 7000 || y < 0 || y > 1600 { continue; }
                } else if x < 600 || x > 3200 || y < 400 || y > 1500 { continue; }
                let sc = score_of(&st, args.plan_seed);
                // Signature dedup within the layer.
                let mut obj_sig = (0i32, 0i32);
                for idx in 0..128 {
                    if let Some(o) = st.objects.get(idx) {
                        if o.alive && matches!(o.id, 0x30 | 0x33 | 0x46 | 0x32 | 0x4c | 0x4e | 0x51 | 0x52 | 0x15 | 0x31 | 0x2f | 0x54 | 0x71) {
                            obj_sig.0 += o.x_px() * 3 + o.y_px();
                            obj_sig.1 += o.extra[4] as i32 + o.extra[5] as i32 * 7;
                        }
                    }
                }
                let key = (x / 2, y / 2, st.player.xvel / 48, st.player.yvel / 48,
                    st.player.gsp / 48,
                    (st.player.airborne as u8) | ((st.player.rolling as u8) << 1)
                        | ((st.player.on_object as u8) << 2) | (st.player.height << 3),
                    st.player.angle / 16, st.player.rings, obj_sig.0 / 4, obj_sig.1);
                if let Some(&prev) = seen.get(&key) {
                    if prev >= sc { continue; }
                }
                seen.insert(key, sc);
                nodes.push(Node { parent: nid as i32, bits,
                    sonic: Some(Box::new(st)), lvl: child_lvl, score: sc });
                let cid = nodes.len() - 1;
                cand.push(cid);
                if sc > best.0 { best = (sc, cid); }
                if args.plan_seed >= 10 {
                    if (x - tx).abs() <= tr && (y - ty).abs() <= tr {
                        goal = Some(cid);
                    }
                } else if (x >= tx && y >= ty - tr) || ((x - tx).abs() <= tr && (y - ty).abs() <= tr && x >= tx - tr) {
                    if x >= 1780 && y > 900 { goal = Some(cid); }
                }
            }
            nodes[nid].sonic = Some(Box::new(parent));
        }
        if cand.is_empty() { println!("micro: layer {} empty", depth); break; }
        // Selection: half global score, half bucket diversity
        // (x/y/air bands), so shaft-stand states cannot
        // monopolise the beam.
        cand.sort_by_key(|&id| std::cmp::Reverse(nodes[id].score));
        let mut next: Vec<usize> = Vec::new();
        let mut chosen: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for &id in cand.iter().take(beam / 2) {
            if chosen.insert(id) { next.push(id); }
        }
        let mut buckets: std::collections::HashMap<(i32, i32, bool), usize> =
            std::collections::HashMap::new();
        for &id in &cand {
            if next.len() >= beam { break; }
            if chosen.contains(&id) { continue; }
            let s = nodes[id].sonic.as_ref().unwrap();
            let b = (s.player.x_px() / 48, s.player.y_px() / 48, s.player.airborne);
            let c = buckets.entry(b).or_insert(0);
            if *c < 24 { *c += 1; chosen.insert(id); next.push(id); }
        }
        for &id in &cand {
            if next.len() >= beam { break; }
            if chosen.insert(id) { next.push(id); }
        }
        // Free non-selected states (keep arena for records).
        for &id in &cand {
            if !chosen.contains(&id) { nodes[id].sonic = None; }
        }
        for &id in &layer { nodes[id].sonic = None; }
        layer = next;
        if depth % 20 == 0 || goal.is_some() {
            let b = nodes[best.1].sonic.as_ref()
                .map(|s| (s.player.x_px(), s.player.y_px(), s.player.rings));
            let mx = layer.iter().filter_map(|&id| nodes[id].sonic.as_ref())
                .map(|s| s.player.x_px()).max().unwrap_or(0);
            println!("micro: depth {} layer {} cand {} generated {} best {:?} layer_max_x {} wall_s {:.1}",
                depth, layer.len(), cand.len(), generated, b, mx, t0.elapsed().as_secs_f64());
        }
        if goal.is_some() { break; }
    }
    let end = goal.unwrap_or(best.1);
    let mut suffix: Vec<u8> = Vec::new();
    let mut cur = end as i32;
    while cur > 0 {
        suffix.push(nodes[cur as usize].bits);
        cur = nodes[cur as usize].parent;
    }
    suffix.reverse();
    let mut full = root_inputs.clone();
    full.extend_from_slice(&suffix);
    let end_state = nodes[end].sonic.as_ref()
        .map(|s| (s.player.x_px(), s.player.y_px(), s.player.rings, s.player.xvel, s.player.yvel));
    println!("micro: {} suffix {} total {} end {:?} generated {}",
        if goal.is_some() { "GOAL" } else { "BEST" },
        suffix.len(), full.len(), end_state, generated);
    if let Some(path) = &args.record {
        let _ = std::fs::write(path, format_rle(&full));
        println!("micro: recorded {} frames to {path}", full.len());
    }
}
#[cfg(not(feature = "dev-tools"))]
fn run_micro(_args: &Args, _sonic: Sonic) {
    eprintln!("sonic-dev: micro requires --features dev-tools");
}

#[cfg(feature = "dev-tools")]
mod planner {
    use super::*;
// ---------------------------------------------------------------------------
// Planner (Task B, dev harness only): beam search over macro
// actions on cloned engine states (dev-tools Clone impls +
// dev_fast tick: audio synthesis and VDP rendering skipped,
// gameplay evolution identical). The heuristic Autopilot is
// one macro policy among fixed input patterns (run/jump/roll/
// wait/tap, both directions, varied jump timing/hold). Search
// emits pad bits only -- no cheats, no state edits. The final
// input record is always replay-verified in full mode
// (dev_fast=false) through the normal --replay path before
// any completion claim.

struct PlanNode {
    sonic: Sonic,
    auto: Autopilot,
    inputs: Vec<u8>,
    deaths: u32,
    score: f64,
    best_x: i32,
    boss_min_hits: i32,
    ss_entered: bool,
    ss_exited: bool,
    emeralds: u8,
    rings_at_ss: u16,
    max_rings: u16,
    path: Vec<(i32, i32)>,
    wp_idx: usize,
}

fn plan_goal(sonic: &Sonic, giant_ring: bool) -> ((i32, i32), u8, Vec<(i32, i32)>) {
    // (goal, kind 0 signpost 1 capsule 2 giant 3 none, lampposts)
    let mut signpost = None;
    let mut capsule = None;
    let mut giant = None;
    let mut lamps: Vec<(i32, i32)> = Vec::new();
    for pl in &sonic.placements {
        match pl.id {
            0x0d => { if signpost.is_none() { signpost = Some((pl.x, pl.y)); } }
            0x3e => match capsule {
                None => capsule = Some((pl.x, pl.y)),
                Some((_, cy)) if pl.y < cy => capsule = Some((pl.x, pl.y)),
                _ => (),
            },
            0x4b => { if giant.is_none() { giant = Some((pl.x, pl.y)); } }
            0x79 => lamps.push((pl.x, pl.y)),
            _ => (),
        }
    }
    lamps.sort();
    if giant_ring {
        if let Some(g) = giant {
            return (g, 2, lamps);
        }
    }
    if let Some(c) = capsule {
        (c, 1, lamps)
    } else if let Some(s) = signpost {
        (s, 0, lamps)
    } else if sonic.flow.zone == 5 && sonic.flow.act == 2 {
        // SBZ3 exit is the final spring row (x3600-3824,
        // y152) launching into Final Zone.
        ((3728, 120), 3, lamps)
    } else if sonic.flow.zone == 6 {
        // Final Zone slot-22 machine platform; the
        // old (3200,384) was the pre-remap arena.
        ((9488, 1452), 3, lamps)
    } else if let Some(l) = &sonic.level {
        ((l.width_px() - 64, sonic.player.y_px()), 3, lamps)
    } else {
        ((0, 0), 3, lamps)
    }
}

fn plan_completed(sonic: &Sonic, start_zone: u8, start_act: u8, giant_ring: bool, ss_exited: bool) -> bool {
    if (sonic.flow.mode == 6 || sonic.flow.mode == 9) && !giant_ring {
        return true;
    }
    if sonic.flow.mode == 5 && !giant_ring {
        return true; // giant-ring SS entry during a normal run
    }
    if giant_ring && ss_exited {
        return true; // entered SS in-act and came back out
    }
    (sonic.flow.zone != start_zone || sonic.flow.act != start_act)
        && sonic.flow.mode == 4
        && !giant_ring
}

fn plan_score(
    node: &PlanNode,
    goal: (i32, i32),
    goal_kind: u8,
    lamps: &[(i32, i32)],
    rings_weight: f64,
    giant_ring: bool,
    nav: &NavField,
) -> f64 {
    let s = &node.sonic;
    if s.flow.mode == 8 || s.flow.mode == 1 || s.flow.mode == 3 {
        return -1.0e12;
    }
    let px = s.player.x_px();
    let py = s.player.y_px();
    let mut score = 0.0f64;
    // Progress: raw x dominates (every act's exit is at
    // the right end), lampposts passed are a monotone
    // bonus, goal distance is a weak tiebreak. (A
    // distance-to-next-waypoint term traps the beam on
    // top of a lamppost: leaving it increases distance.)
    score += node.wp_idx as f64 * 25000.0;
    let lamps_passed = lamps.iter().filter(|l| px > l.0).count();
    score += lamps_passed as f64 * 3000.0;
    if s.flow.mode == 5 {
        score += px as f64 * 0.1;
    } else if let Some(d) = nav.dist_at(px, py) {
        // Route-graph distance to the goal dominates;
        // raw x is a weak tiebreak inside a cell band.
        score -= d as f64 * 110.0;
        score += px as f64 * 0.5;
    } else {
        // Unreachable in the nav graph (pit fall, dead-end
        // pocket): must score far below any reachable
        // state, or the beam chases falls out of the level.
        let gd = (((goal.0 - px) as f64).powi(2) + ((goal.1 - py) as f64).powi(2)).sqrt();
        score -= 90000.0 + gd * 0.8;
        score += px as f64 * 0.5;
    }
    // Loop avoidance: penalise revisiting this node's own
    // segment-end positions (standing still, oscillating,
    // or circling a local optimum all accumulate penalty).
    let mut revisit = 0.0f64;
    for &(hx, hy) in &node.path {
        if (hx - px).abs() < 44 && (hy - py).abs() < 44 {
            revisit += 80.0;
        }
    }
    score -= revisit.min(3500.0);
    // Velocity toward the goal side, plus raw speed:
    // momentum sections (GHZ1 channel crossed by the demo
    // at gsp 3300-4459 rolling, capture RAM) are only
    // passable fast, and slow states in them are dead
    // ends the beam must not prefer.
    score += (s.player.xvel as f64 / 256.0) * 40.0;
    let spd = s.player.gsp.abs() as f64 / 256.0;
    score += spd * 90.0 + spd * spd * 6.0;
    score += s.player.rings as f64 * rings_weight;
    score += node.max_rings as f64 * rings_weight * 0.25;
    score -= node.deaths as f64 * 8000.0;
    score -= node.inputs.len() as f64 * 0.35; // prefer faster
    if s.player.dead {
        score -= 4000.0;
    }
    if s.flow.mode == 5 {
        // In special stage: progress = SS rings + emerald.
        score += 50000.0;
        if let Some(ss) = &s.special {
            score += ss.rings() as f64 * 60.0;
            let (sx, sy) = ss.player_pos();
            score -= (((sx >> 8) - 736) as f64).abs() * 0.01;
            score -= (((sy >> 8) - 688) as f64).abs() * 0.01;
        }
    }
    if node.ss_entered {
        score += 60000.0 + node.rings_at_ss as f64 * 40.0;
    }
    if node.ss_exited {
        score += 80000.0;
        if node.emeralds != 0 {
            score += 50000.0;
        }
    }
    // Boss hits landed: initial count is 16 in Final
    // Zone (ROM $21=$10), 8 elsewhere (v169 batch 4b;
    // the old flat 8 gave FZ's first 8 hits no credit).
    let boss_initial: i32 = if s.flow.zone == 6 { 16 } else { 8 };
    if let Some(boss) = &s.boss {
        if goal_kind == 1 || boss.state <= 1 {
            score += (boss_initial - boss.hits_left as i32).max(0) as f64 * 6000.0;
            if boss.state >= 2 {
                score += 30000.0;
            }
        }
    }
    if node.boss_min_hits < 99 {
        score += (boss_initial - node.boss_min_hits).max(0) as f64 * 6000.0;
        if node.boss_min_hits == 0 {
            score += 30000.0;
        }
    }
    let _ = giant_ring;
    score
}

// Navigation distance field for planner scoring: BFS over
// standable 16px cells from the goal, with walk/step/fall/
// jump edges plus platform/spring/elevator/teleporter
// cells from placements. Approximate and undirected; it is
// a heuristic for search, never a completion claim.
struct NavField {
    w: i32,
    h: i32,
    dist: Vec<i32>, // cells, -1 unreachable
    standable: Vec<bool>,
    // v76: BFS predecessor (cell index toward goal, -1
    // none). Greedy +-3 descent in path_from stalled at
    // spring/elevator/teleporter edges (dist jumps over
    // >3 cells), so the audited intended route stopped
    // after 9-39 points in every blocked act; following
    // parents gives the full nav route to the goal.
    parent: Vec<i32>,
}

impl NavField {
    fn build(sonic: &Sonic, goal: (i32, i32)) -> NavField {
        let level = match &sonic.level {
            Some(l) => l,
            None => return NavField { w: 0, h: 0, dist: Vec::new(), standable: Vec::new(), parent: Vec::new() },
        };
        let w = (level.width_px() / 16).max(1);
        let h = (level.height_px() / 16).max(1);
        let n = (w * h) as usize;
        let mut solid = vec![false; n];
        let mut gy = 0;
        while gy < h {
            let mut gx = 0;
            while gx < w {
                solid[(gy * w + gx) as usize] =
                    level.solid_at(gx * 16 + 8, gy * 16 + 8, 0);
                gx += 1;
            }
            gy += 1;
        }
        let is_solid = |gx: i32, gy: i32| -> bool {
            if gx < 0 || gy < 0 || gx >= w {
                return true;
            }
            if gy >= h {
                return false;
            }
            solid[(gy * w + gx) as usize]
        };
        let mut standable = vec![false; n];
        let mut gy = 0;
        while gy < h {
            let mut gx = 0;
            while gx < w {
                // Slope-tolerant: floor within two cells
                // below (or diagonally below with the
                // diagonal cell itself clear), headroom
                // clear. The diagonal-clear condition is
                // v8: without it every cell beside a
                // vertical wall was standable (diagonal
                // wall cell below), so nav distance
                // climbed the SLZ3 x2816 wall face and
                // all planners converged on that trap.
                standable[(gy * w + gx) as usize] = !is_solid(gx, gy)
                    && !is_solid(gx, gy - 1)
                    && (is_solid(gx, gy + 1) || is_solid(gx, gy + 2)
                        || (is_solid(gx - 1, gy + 1) && !is_solid(gx - 1, gy))
                        || (is_solid(gx + 1, gy + 1) && !is_solid(gx + 1, gy)));
                gx += 1;
            }
            gy += 1;
        }
        // Platform-like placements: standable cell above them.
        let mut spring_cells: Vec<(i32, i32)> = Vec::new();
        let mut bumper_cells: Vec<(i32, i32)> = Vec::new();
        let mut hspring_cells: Vec<(i32, i32)> = Vec::new();
        let mut fan_cells: Vec<(i32, i32)> = Vec::new();
        let mut seesaw_cells: Vec<(i32, i32)> = Vec::new();
        let mut tele_cells: Vec<(i32, i32, u8)> = Vec::new();
        let mut elev_cols: Vec<i32> = Vec::new();
        for pl in &sonic.placements {
            let gx = pl.x.div_euclid(16);
            let gy = pl.y.div_euclid(16);
            match pl.id {
                0x18 | 0x15 | 0x5a | 0x59 | 0x56 | 0x2f | 0x30 | 0x31
                | 0x54 | 0x12 | 0x1a | 0x11 | 0x5e | 0x1c | 0x3b
                | 0x49 | 0x7d | 0x26 | 0x33 | 0x63 | 0x16 | 0x17
                | 0x32 | 0x3c | 0x3e | 0x0d | 0x4b | 0x65
                // v7 objects: invisible/moving blocks, spoke
                // platforms, collapsing floor, LZ block,
                // staircase, LZ door, gargoyle head. Without
                // these, riding states scored nav-unreachable
                // and the beam discarded the only route
                // (MZ2 upper, LZ3 spokes).
                | 0x71 | 0x52 | 0x57 | 0x53 | 0x61 | 0x5b | 0x62
                | 0x46 | 0x51 | 0x69 | 0x6c | 0x70
                // v9: SBZ wheel/orbit/door/waypoint-chain
                // platforms are route mechanisms; without
                // standable cells the $6f chain (SBZ1 final
                // segment) scored nav-unreachable.
                | 0x66 | 0x67 | 0x6b | 0x6f
                | 0x0b | 0x47 => {
                    // Mark a small span above the object.
                    let mut dx = -2;
                    while dx <= 2 {
                        let mut dy = -3;
                        while dy <= 0 {
                            let (cx, cy) = (gx + dx, gy + dy);
                            if cx >= 0 && cy >= 0 && cx < w && cy < h
                                && !is_solid(cx, cy) && !is_solid(cx, cy - 1)
                            {
                                standable[(cy * w + cx) as usize] = true;
                            }
                            dy += 1;
                        }
                        dx += 1;
                    }
                    // v76: moving-platform travel columns.
                    // $31 MZ block sinks travel table
                    // [112,160,80,120,56,88,184,112] by
                    // subtype low&7 (ROM $B6A4, guest
                    // objects.rs); $30 button platform
                    // lowers 144 / osc64 up; $2f osc
                    // platform rises <=96. Origin-only
                    // marking left MZ3 nav-unreachable
                    // east of 4264,728 (lift4416,828 s23
                    // /4688,796 s23 ride was invisible).
                    let travel: Option<(i32, i32, i32)> =
                        match pl.id {
                            0x31 => {
                                const T: [i32; 8] = [112, 160, 80, 120, 56, 88, 184, 112];
                                let low = if pl.subtype >= 0x80 { 0 } else { (pl.subtype & 0x07) as usize };
                                Some((-3, -2, T[low] / 16 + 1))
                            }
                            0x30 => Some((-2, -11, 0)),
                            0x2f => Some((-2, -8, 0)),
                            _ => None,
                        };
                    if let Some((dxr, dy0, dy1)) = travel {
                        // v85: endpoints only. Full travel
                        // columns were walk-climbable in nav
                        // (dy+-2 steps), leaking goal dist
                        // up MZ1 $31 4176,860 / MZ3 shaft
                        // walls no jump can climb; a ride
                        // connects origin/sunk tops only.
                        let mut dx = dxr;
                        while dx <= -dxr {
                            for dy in [dy0, dy0 + 1, dy1 - 1, dy1] {
                                let (cx, cy) = (gx + dx, gy + dy);
                                if cx >= 0 && cy >= 0 && cx < w && cy < h
                                    && !is_solid(cx, cy) && !is_solid(cx, cy - 1)
                                {
                                    standable[(cy * w + cx) as usize] = true;
                                }
                            }
                            dx += 1;
                        }
                    }
                    if pl.id == 0x6f && pl.subtype >= 0x80 {
                        // Mark the whole rectangular chain
                        // path (guest group origins/corners,
                        // objects.rs ID_WAYPOINT_PLATFORM) so
                        // nav distance follows the ride.
                        const GROUPS: [(i32, i32); 6] = [
                            (3712, 880), (3968, 736), (4224, 624),
                            (3968, 1392), (7040, 1648), (7296, 1504),
                        ];
                        const CORNERS: [(i32, i32); 4] =
                            [(-108, 0), (111, -110), (111, -48), (-108, 62)];
                        let group = (((pl.subtype >> 4) & 0x07) as usize).min(5);
                        let (ox, oy) = GROUPS[group];
                        for ci in 0..4 {
                            let (ax, ay) = (ox + CORNERS[ci].0, oy + CORNERS[ci].1);
                            let (bx, by) = (ox + CORNERS[(ci + 1) % 4].0, oy + CORNERS[(ci + 1) % 4].1);
                            let steps = ((bx - ax).abs().max((by - ay).abs()) / 16).max(1);
                            let mut si = 0;
                            while si <= steps {
                                let px = ax + (bx - ax) * si / steps;
                                let py = ay + (by - ay) * si / steps;
                                let (cx, cy) = (px.div_euclid(16), py.div_euclid(16) - 1);
                                if cx >= 0 && cy >= 0 && cx < w && cy < h
                                    && !is_solid(cx, cy)
                                {
                                    standable[(cy * w + cx) as usize] = true;
                                }
                                si += 1;
                            }
                        }
                    }
                    if pl.id == 0x59 {
                        elev_cols.push(gx);
                    }
                    if pl.id == 0x47 {
                        bumper_cells.push((gx, gy));
                    }
                    if pl.id == 0x5e {
                        // Seesaw launch is vy-1024 (36px
                        // rise), not a spring: link only
                        // nearby cells (v8; the spring link
                        // leaked nav distance up 16 cells
                        // through SLZ3 ceilings).
                        seesaw_cells.push((gx, gy));
                    }
                }
                0x41 => {
                    if pl.subtype & 0x10 != 0 {
                        hspring_cells.push((gx, gy));
                    } else {
                        spring_cells.push((gx, gy));
                    }
                }
                0x5d => fan_cells.push((gx, gy)),
                0x72 => {
                    tele_cells.push((gx, gy, pl.subtype));
                    // Source and destination cells are
                    // standable for nav purposes (tube
                    // arrival drops from the destination).
                    let (dx_px, dy_px) =
                        sonic1::sonic::teleport_destination(pl.subtype);
                    for (cx0, cy0) in
                        [(gx, gy), (dx_px.div_euclid(16), dy_px.div_euclid(16))]
                    {
                        let mut dx = -2;
                        while dx <= 2 {
                            let mut dy = -2;
                            while dy <= 2 {
                                let (cx, cy) = (cx0 + dx, cy0 + dy);
                                if cx >= 0 && cy >= 0 && cx < w && cy < h
                                    && !is_solid(cx, cy)
                                {
                                    standable[(cy * w + cx) as usize] = true;
                                }
                                dy += 1;
                            }
                            dx += 1;
                        }
                    }
                }
                _ => (),
            }
        }
        // BFS from nearest standable to goal.
        let mut dist = vec![-1i32; n];
        let mut parent = vec![-1i32; n];
        let mut queue: Vec<(i32, i32)> = Vec::new();
        let (ggx, ggy) = (goal.0.div_euclid(16), goal.1.div_euclid(16));
        let mut best: Option<(i32, i32, i32)> = None;
        let mut dy = -12;
        while dy <= 12 {
            let mut dx = -12;
            while dx <= 12 {
                let (cx, cy) = (ggx + dx, ggy + dy);
                if cx >= 0 && cy >= 0 && cx < w && cy < h
                    && standable[(cy * w + cx) as usize]
                {
                    let d = dx.abs() + dy.abs();
                    if best.map(|b| d < b.2).unwrap_or(true) {
                        best = Some((cx, cy, d));
                    }
                }
                dx += 1;
            }
            dy += 1;
        }
        if let Some((cx, cy, _)) = best {
            dist[(cy * w + cx) as usize] = 0;
            queue.push((cx, cy));
        }
        let stand = |standable: &[bool], gx: i32, gy: i32| -> bool {
            gx >= 0 && gy >= 0 && gx < w && gy < h
                && standable[(gy * w + gx) as usize]
        };
        let mut head = 0usize;
        while head < queue.len() {
            let (gx, gy) = queue[head];
            head += 1;
            let d = dist[(gy * w + gx) as usize];
            let visit = |nx: i32, ny: i32, cost: i32,
                             dist: &mut Vec<i32>, queue: &mut Vec<(i32, i32)>,
                             parent: &mut Vec<i32>| {
                // v76: mechanism/jump edges must not leak
                // through solid walls (fan link crossed
                // SLZ1 x3844 wall y532-1012, jump crossed
                // LZ2 x2800 column, both probe-solid).
                // Sample the straight segment body+head;
                // teleporter cost24 is exempt (tube travel
                // is not a straight line).
                let mut clear = true;
                // Shallow edges: head cell only (straight
                // segment body clips slope terrain, MZ3
                // 4264,728->4688,796 went nav-unreachable).
                // Mechanism edges (cost6-8, dy>2: hspring/
                // fan/spring/bumper/seesaw/elevator):
                // body+head (hspring link crossed SLZ3
                // x2824 wall diagonally dy4). Deep falls
                // arc out over ledges, exempt.
                let shallow = cost >= 4 && cost != 24
                    && (ny - gy).abs() <= 2;
                let mech = (6..=8).contains(&cost)
                    && (ny - gy).abs() > 2;
                // v76: walk step dy+-2 (cost1) linked
                // standable cells through floors (MZ2
                // 1031,1361 nav8 to chamber1030,1489
                // through floor1384). Body+head sample.
                let walk = cost == 1 && (ny - gy).abs() > 1;
                if shallow || mech || walk {
                    let steps = (nx - gx).abs().max((ny - gy).abs());
                    let mut t = 1;
                    while t < steps {
                        let sx = gx + (nx - gx) * t / steps;
                        let sy = gy + (ny - gy) * t / steps;
                        if is_solid(sx, sy - 1)
                            || ((mech || walk) && is_solid(sx, sy))
                        {
                            clear = false;
                            break;
                        }
                        t += 1;
                    }
                }
                if clear && stand(standable_ref(&standable), nx, ny) {
                    let idx = (ny * w + nx) as usize;
                    if dist[idx] < 0 || dist[idx] > d + cost {
                        dist[idx] = d + cost;
                        parent[idx] = gy * w + gx;
                        queue.push((nx, ny));
                    }
                }
            };
            // Walk / step.
            for dx in [-1i32, 1] {
                for dy in [-2i32, -1, 0, 1, 2] {
                    visit(gx + dx, gy + dy, 1, &mut dist, &mut queue, &mut parent);
                }
            }
            // Fall predecessors: standable cells above that
            // can drop onto this cell. (BFS runs from the
            // goal, so edges are generated in reverse:
            // predecessors that can reach this cell. The
            // undirected version leaked goal distance down
            // into pits that cannot be climbed out of,
            // e.g. the GHZ1 x6887 channel below the y644
            // plateau -- Task B planner trap.)
            for dx in [-3i32, -2, -1, 0, 1, 2, 3] {
                let mut fy = gy - 1;
                while fy >= 0 && fy >= gy - 40 {
                    if is_solid(gx + dx, fy) {
                        break;
                    }
                    if stand(&standable, gx + dx, fy) {
                        visit(gx + dx, fy, 2 + dx.abs(), &mut dist, &mut queue, &mut parent);
                        break;
                    }
                    fy -= 1;
                }
            }
            // Jump (v8 tightened): rise up to 5 cells
            // (80px; jump apex ~96px), dx limited when
            // rising, arc clearance sampled at quarters.
            // The old dx14/rise6 edge leaked goal distance
            // through the SLZ3 x2816 wall (top y784 from
            // floor y992), so every planner converged on
            // the impassable middle spring wall.
            let mut dx = -14i32;
            while dx <= 14 {
                if dx != 0 {
                    let mut dy = -4i32;
                    while dy <= 5 {
                        let dx_max = if dy >= 3 {
                            8
                        } else if dy >= 0 {
                            11
                        } else {
                            14
                        };
                        let (nx, ny) = (gx + dx, gy + dy);
                        // v76: dense arc sampling (quarter
                        // samples missed MZ2 column x1546
                        // top1320 under band1288 and SLZ1
                        // wall x3846; nav leaked over both).
                        let mut arc_clear = true;
                        if dx.abs() <= dx_max && stand(&standable, nx, ny) {
                            let step = if dx > 0 { 1 } else { -1 };
                            let mut sx = gx;
                            while sx != nx {
                                sx += step;
                                if is_solid(sx, gy.min(ny) - 3)
                                    || is_solid(sx, gy.min(ny) - 2)
                                {
                                    arc_clear = false;
                                    break;
                                }
                            }
                        }
                        if dx.abs() <= dx_max
                            && stand(&standable, nx, ny)
                            && arc_clear
                            && !is_solid(gx, gy - 2)
                            && !is_solid(nx, ny - 2)
                        {
                            visit(nx, ny, 3 + dx.abs(), &mut dist, &mut queue, &mut parent);
                        }
                        dy += 1;
                    }
                }
                dx += 1;
            }
            // v70 ramp launch: SLZ girder layers are
            // 108-148px apart (1276->1132 etc), above the
            // 80px jump edge, so nav distance was
            // discontinuous (1276 slab d638 vs 1132 d146)
            // and the planner preferred wall pins / the
            // east-lower trap over the correct slab.
            // A running ramp lip + jump gains the layer;
            // model as a predecessor 6-10 cells below and
            // 6-14 across, with the rising arc sampled at
            // quarters (head+body cells clear) so the edge
            // cannot leak straight through a slab.
            // v85: ramp edge dx<=10/dy<=8. dx14/dy10
            // leaked over MZ1 wall3957 (dx224,dy112),
            // LZ1 $61/button, SBZ1 plateau8181 and
            // MZ3 shaft (dy160) -- rises no ramp+jump
            // (apex ~96) can make; SLZ layers are
            // 108-148px with dx<=160.
            let mut dx = -10i32;
            while dx <= 10 {
                if dx.abs() >= 6 {
                    let mut dy = 6i32;
                    while dy <= 8 {
                        let (nx, ny) = (gx + dx, gy + dy);
                        if stand(&standable, nx, ny)
                            && !is_solid(gx, gy - 2)
                            && !is_solid(nx, ny - 2)
                        {
                            let mut clear = true;
                            let mut t = 1i32;
                            while t < 4 {
                                let sx = gx + dx * t / 4;
                                // Head cell along the arc
                                // from predecessor (ny-1)
                                // to this cell (gy-1).
                                let hy = gy - 1 + dy * (4 - t) / 4;
                                if is_solid(sx, hy)
                                    || is_solid(sx, hy + 1)
                                {
                                    clear = false;
                                }
                                t += 1;
                            }
                            if clear {
                                visit(nx, ny, 12 + dx.abs(), &mut dist, &mut queue, &mut parent);
                            }
                        }
                        dy += 1;
                    }
                }
                dx += 1;
            }
            // Seesaw launch: small hop (vx+-2, vy-4 px/f)
            // to cells within 8 across / 4 up.
            for &(sx, sy) in &seesaw_cells {
                if (gx - sx).abs() <= 8 && gy >= sy - 6 && gy < sy - 1 {
                    let mut tx = sx - 2;
                    while tx <= sx + 2 {
                        let mut ty = sy - 3;
                        while ty <= sy {
                            visit(tx, ty, 6, &mut dist, &mut queue, &mut parent);
                            ty += 1;
                        }
                        tx += 1;
                    }
                }
            }
            // Bumper launch (replan-b): SYZ routes bounce
            // off $47 bumpers radially; without a link the
            // nav field is unreachable from spawn in all
            // SYZ acts. Reverse edge: a cell within bounce
            // range of a bumper is reached from cells
            // adjacent to that bumper.
            for &(sx, sy) in &bumper_cells {
                if (gx - sx).abs() <= 12 && (gy - sy).abs() <= 14 {
                    let mut tx = sx - 2;
                    while tx <= sx + 2 {
                        let mut ty = sy - 2;
                        while ty <= sy + 2 {
                            visit(tx, ty, 8, &mut dist, &mut queue, &mut parent);
                            ty += 1;
                        }
                        tx += 1;
                    }
                }
            }
            // Spring/seesaw launch: cell near a spring links
            // to standable cells well above it (and reverse).
            for &(sx, sy) in &spring_cells {
                // Predecessors only: cell above a spring is
                // reached from the spring cell.
                if (gx - sx).abs() <= 6 && gy >= sy - 16 && gy < sy - 4 {
                    let mut tx = sx - 2;
                    while tx <= sx + 2 {
                        let mut ty = sy - 3;
                        while ty <= sy {
                            visit(tx, ty, 6, &mut dist, &mut queue, &mut parent);
                            ty += 1;
                        }
                        tx += 1;
                    }
                }
            }
            // Horizontal spring: cell beside it is reached
            // from the spring cell (either side, approx).
            for &(sx, sy) in &hspring_cells {
                if (gy - sy).abs() <= 4 && (gx - sx).abs() >= 4 && (gx - sx).abs() <= 20 {
                    let mut tx = sx - 2;
                    while tx <= sx + 2 {
                        let mut ty = sy - 3;
                        while ty <= sy {
                            visit(tx, ty, 6, &mut dist, &mut queue, &mut parent);
                            ty += 1;
                        }
                        tx += 1;
                    }
                }
            }
            // Fan (v8): $5D is horizontal wind, not a
            // vertical lift; link sideways like a
            // horizontal spring. The old up-18-cells link
            // leaked nav distance through SLZ ceilings.
            for &(sx, sy) in &fan_cells {
                if (gy - sy).abs() <= 6 && (gx - sx).abs() >= 4 && (gx - sx).abs() <= 20 {
                    let mut tx = sx - 2;
                    while tx <= sx + 2 {
                        let mut ty = sy - 3;
                        while ty <= sy + 3 {
                            visit(tx, ty, 6, &mut dist, &mut queue, &mut parent);
                            ty += 1;
                        }
                        tx += 1;
                    }
                }
            }
            // Elevator columns: vertical link.
            for &ex in &elev_cols {
                if (gx - ex).abs() <= 2 {
                    let mut ty = gy - 24;
                    while ty <= gy + 24 {
                        // No solid floor between the cells
                        // (v8: the unchecked column leaked
                        // through SLZ/SBZ floors).
                        let (lo, hi) = if ty < gy { (ty, gy) } else { (gy, ty) };
                        let mut clear = true;
                        let mut cy = lo + 1;
                        while cy < hi {
                            if is_solid(gx, cy) {
                                clear = false;
                                break;
                            }
                            cy += 1;
                        }
                        if clear {
                            visit(gx, ty, 8, &mut dist, &mut queue, &mut parent);
                        }
                        ty += 1;
                    }
                }
            }
            // Teleporters ($72 tube, ROM $16668):
            // directed source -> waypoint destination.
            // BFS runs from the goal, so a cell near a
            // destination is reached from the source
            // teleporter cells. Cost ~ spin+travel.
            for &(tx0, ty0, subtype) in &tele_cells {
                let (dx_px, dy_px) =
                    sonic1::sonic::teleport_destination(subtype);
                let (dgx, dgy) =
                    (dx_px.div_euclid(16), dy_px.div_euclid(16));
                if (gx - dgx).abs() <= 3 && (gy - dgy).abs() <= 3 {
                    let mut dx = -2;
                    while dx <= 2 {
                        let mut dy = -2;
                        while dy <= 2 {
                            visit(tx0 + dx, ty0 + dy, 24, &mut dist, &mut queue, &mut parent);
                            dy += 1;
                        }
                        dx += 1;
                    }
                }
            }
        }
        NavField { w, h, dist, standable, parent }
    }

    // Distance in cells from (px,py) to goal, searching a
    // small neighbourhood for a standable cell. None if
    // unreachable/unknown.
    // v10: greedy descent path from (px,py) to the nav
    // goal, for route/waypoint analysis (dev only).
    fn path_from(&self, px: i32, py: i32) -> Vec<(i32, i32, i32)> {
        let mut out: Vec<(i32, i32, i32)> = Vec::new();
        if self.w == 0 { return out; }
        let (mut gx, mut gy) = (px.div_euclid(16), py.div_euclid(16));
        // Snap to nearest reachable standable cell.
        let mut best: Option<(i32, i32, i32)> = None;
        for dy in -6..=9 {
            for dx in -4..=4 {
                let (cx, cy) = (gx + dx, gy + dy);
                if cx >= 0 && cy >= 0 && cx < self.w && cy < self.h {
                    let idx = (cy * self.w + cx) as usize;
                    if self.standable[idx] && self.dist[idx] >= 0 {
                        let v = self.dist[idx] + dx.abs() + dy.abs();
                        if best.map(|b| v < b.2).unwrap_or(true) {
                            best = Some((cx, cy, v));
                        }
                    }
                }
            }
        }
        if let Some((cx, cy, _)) = best { gx = cx; gy = cy; } else { return out; }
        // v76: follow BFS parents toward the goal (edges
        // may jump >3 cells: springs/elevators/tubes).
        for _ in 0..8000 {
            let idx = (gy * self.w + gx) as usize;
            let d = self.dist[idx];
            out.push((gx * 16 + 8, gy * 16 + 8, d));
            if d <= 0 { break; }
            let p = self.parent[idx];
            if p < 0 { break; }
            let (nx, ny) = (p % self.w, p / self.w);
            if nx == gx && ny == gy { break; }
            gx = nx; gy = ny;
        }
        out
    }

    fn dist_at(&self, px: i32, py: i32) -> Option<i32> {
        if self.w == 0 {
            return None;
        }
        let (gx, gy) = (px.div_euclid(16), py.div_euclid(16));
        let mut best: Option<i32> = None;
        let mut dy = -6;
        while dy <= 9 {
            let mut dx = -2;
            while dx <= 2 {
                let (cx, cy) = (gx + dx, gy + dy);
                if cx >= 0 && cy >= 0 && cx < self.w && cy < self.h {
                    let idx = (cy * self.w + cx) as usize;
                    if self.standable[idx] && self.dist[idx] >= 0 {
                        let v = self.dist[idx] + dx.abs() + dy.abs();
                        if best.map(|b| v < b).unwrap_or(true) {
                            best = Some(v);
                        }
                    }
                }
                dx += 1;
            }
            dy += 1;
        }
        best
    }
}

fn standable_ref(s: &[bool]) -> &[bool] {
    s
}

// Macro action table: (kind, param). Kinds:
// 0 autopilot, 1 autopilot attempt+param, 2 hold bits,
// 3 dir + jump at t=param hold 14, 4 dir + jump at t=param
// hold 6, 5 tap dir (2 on/2 off), 6 dir+down roll then jump
// at t=param, 7 neutral jump hold param, 8 down+dir (roll),
// 9 dir + jump at t=param hold 22 (full height).
fn plan_macros(seg: u32) -> Vec<(u8, i32, u8)> {
    let half = (seg / 2) as i32;
    vec![
        (0, 0, 0),
        (1, 2, 0),
        (2, 0, B_R),
        (2, 0, B_L),
        (2, 0, 0),
        (3, 0, B_R),
        (3, 0, B_L),
        (3, half, B_R),
        (4, 0, B_R),
        (4, half, B_R),
        (5, 0, B_R),
        (8, 0, B_R),
        (8, 0, B_L),
        (6, half + 6, B_R),
        (7, 16, 0),
        (9, 0, B_R),
        (3, 6, B_R),
        (3, 6, B_L),
        (10, half, B_R),
        (13, 0, B_R),
        (15, half, B_R),
        (11, 0, B_R),
    ]
}

pub fn run_planner(args: &Args, mut sonic: Sonic) {
    let start_zone = sonic.flow.zone;
    let start_act = sonic.flow.act;
    let (goal, goal_kind, lamps) = plan_goal(&sonic, args.giant_ring);
    println!(
        "planner: zone {} act {} goal ({},{}) kind {} lamps {:?} beam {} seg {} max {} giant_ring {}",
        start_zone, start_act, goal.0, goal.1, goal_kind, lamps,
        args.plan_beam, args.plan_seg, args.plan_max, args.giant_ring as u8
    );
    let nav = NavField::build(&sonic, goal);
    println!(
        "planner: nav {}x{} start_dist {:?} goal_dist0 reachable {}",
        nav.w, nav.h,
        nav.dist_at(args.warp.map(|w| w.0).unwrap_or(sonic.player.x_px()), args.warp.map(|w| w.1).unwrap_or(sonic.player.y_px())),
        nav.dist.iter().filter(|d| **d >= 0).count()
    );
    if args.plan_max == 0 {
        // Nav dump: dist/10 per 64px cell, '.' unreachable,
        // '#' solid-ish (no standable in cell).
        let mut gy = 0;
        while gy < nav.h {
            let mut line = format!("{:5} ", gy * 16);
            let mut gx = 0;
            while gx < nav.w {
                let mut best: Option<i32> = None;
                let mut any_stand = false;
                for dy in 0..4 {
                    for dx in 0..4 {
                        let (cx, cy) = (gx + dx, gy + dy);
                        if cx < nav.w && cy < nav.h {
                            let idx = (cy * nav.w + cx) as usize;
                            if nav.standable[idx] {
                                any_stand = true;
                                if nav.dist[idx] >= 0 && best.map(|b| nav.dist[idx] < b).unwrap_or(true) {
                                    best = Some(nav.dist[idx]);
                                }
                            }
                        }
                    }
                }
                line.push(match best {
                    Some(d) => char::from_digit(((d / 10) % 10) as u32, 10).unwrap_or('?'),
                    None => if any_stand { '.' } else { '#' },
                });
                gx += 4;
            }
            println!("{}", line);
            gy += 4;
        }
        return;
    }
    sonic.dev_fast = true;
    let mut auto0 = Autopilot::new();
    auto0.giant_ring = args.giant_ring;
    // Pre-roll title card with zero input (recorded).
    let mut pre: Vec<u8> = Vec::new();
    while sonic.act_frames == 0 && sonic.flow.mode == 4 && pre.len() < 400 {
        apply_bits(&mut sonic, 0);
        sonic.tick();
        pre.push(0);
        auto0.frame += 1;
    }
    if let Some((wx, wy)) = args.warp {
        apply_warp(&mut sonic, wx, wy);
    }
    let mut root = PlanNode {
        sonic,
        auto: auto0,
        inputs: pre,
        deaths: 0,
        score: 0.0,
        best_x: 0,
        boss_min_hits: 99,
        ss_entered: false,
        ss_exited: false,
        emeralds: 0,
        rings_at_ss: 0,
        max_rings: 0,
        path: Vec::new(),
        wp_idx: 0,
    };
    root.best_x = root.sonic.player.x_px();
    root.score = plan_score(&root, goal, goal_kind, &lamps, args.plan_rings_weight, args.giant_ring, &nav);
    let macros = plan_macros(args.plan_seg);
    let mut beam: Vec<PlanNode> = vec![root];
    // Global expansion counts per quantized cell: children
    // landing in heavily-expanded areas are penalised, so
    // the pool backtracks to other branches when stuck.
    let mut visited: std::collections::HashMap<(i32, i32, u8), u32> =
        std::collections::HashMap::new();
    let pool_cap = (args.plan_beam * 5).max(64);
    let mut best_ever: Option<(f64, i32, usize)> = None;
    let t0 = std::time::Instant::now();
    let mut seg_idx: u64 = 0;
    loop {
        // Completion check on current beam.
        let mut done: Option<PlanNode> = None;
        for node in &beam {
            if plan_completed(&node.sonic, start_zone, start_act, args.giant_ring, node.ss_exited) {
                done = Some(PlanNode {
                    sonic: node.sonic.clone(),
                    auto: node.auto.clone(),
                    inputs: node.inputs.clone(),
                    deaths: node.deaths,
                    score: node.score,
                    best_x: node.best_x,
                    boss_min_hits: node.boss_min_hits,
                    ss_entered: node.ss_entered,
                    ss_exited: node.ss_exited,
                    emeralds: node.emeralds,
                    rings_at_ss: node.rings_at_ss,
                    max_rings: node.max_rings,
                    path: node.path.clone(),
                    wp_idx: node.wp_idx,
                });
                break;
            }
        }
        if let Some(node) = done {
            println!(
                "planner: COMPLETED frames {} deaths {} best_x {} boss_min_hits {} ss_entered {} ss_exited {} rings_at_ss {} emeralds {:06b} max_rings {} mode {} zone {} act {} player ({},{}) rings {} lives {} wall_s {:.1}",
                node.inputs.len(), node.deaths, node.best_x, node.boss_min_hits,
                node.ss_entered as u8, node.ss_exited as u8, node.rings_at_ss,
                node.emeralds, node.max_rings, node.sonic.flow.mode,
                node.sonic.flow.zone, node.sonic.flow.act,
                node.sonic.player.x_px(), node.sonic.player.y_px(),
                node.sonic.player.rings, node.sonic.flow.lives,
                t0.elapsed().as_secs_f64()
            );
            if let Some(path) = &args.record {
                let _ = std::fs::write(path, format_rle(&node.inputs));
                println!("planner: recorded {} frames to {path}", node.inputs.len());
            }
            return;
        }
        if beam.is_empty() || seg_idx * (args.plan_seg as u64) >= args.plan_max * 6 {
            let b = &beam[0];
            println!(
                "planner: FAILED frames {} deaths {} best_x {} boss_min_hits {} ss {} mode {} zone {} act {} player ({},{}) rings {} lives {} wall_s {:.1}",
                b.inputs.len(), b.deaths, b.best_x, b.boss_min_hits,
                b.ss_entered as u8, b.sonic.flow.mode, b.sonic.flow.zone,
                b.sonic.flow.act, b.sonic.player.x_px(), b.sonic.player.y_px(),
                b.sonic.player.rings, b.sonic.flow.lives, t0.elapsed().as_secs_f64()
            );
            if let Some(path) = &args.record {
                let _ = std::fs::write(path, format_rle(&b.inputs));
                println!("planner: recorded {} frames to {path}", b.inputs.len());
            }
            return;
        }
        // Expand the top plan_beam pool nodes; the rest of
        // the pool stays for backtracking.
        let expand_n = args.plan_beam.min(beam.len());
        let mut children: Vec<PlanNode> = Vec::new();
        for node in &beam[..expand_n] {
            for &(kind, param, dir_bit) in &macros {
                let mut child_sonic = node.sonic.clone();
                let mut child_auto = node.auto.clone();
                if kind == 1 {
                    child_auto.attempt = child_auto.attempt.wrapping_add(param as u32);
                }
                let mut inputs = node.inputs.clone();
                let mut deaths = node.deaths;
                let mut was_dead = child_sonic.player.dead;
                let mut best_x = node.best_x;
                let mut boss_min = node.boss_min_hits;
                let mut ss_entered = node.ss_entered;
                let mut ss_exited = node.ss_exited;
                let mut emeralds = node.emeralds;
                let mut rings_at_ss = node.rings_at_ss;
                let mut max_rings = node.max_rings;
                let mut prev_mode = child_sonic.flow.mode;
                let mut jump_hold: u32 = 0;
                let mut t: u32 = 0;
                while t < args.plan_seg {
                    let bits: u8 = match kind {
                        0 | 1 => child_auto.decide(&child_sonic),
                        2 => dir_bit,
                        3 | 4 | 9 => {
                            if t as i32 == param && !child_sonic.player.airborne {
                                jump_hold = match kind { 4 => 6, 9 => 22, _ => 14 };
                            }
                            if jump_hold > 0 {
                                jump_hold -= 1;
                                dir_bit | B_B
                            } else {
                                dir_bit
                            }
                        }
                        5 => if t % 4 < 2 { dir_bit } else { 0 },
                        6 => {
                            if t as i32 == param && !child_sonic.player.airborne {
                                jump_hold = 14;
                            }
                            if jump_hold > 0 {
                                jump_hold -= 1;
                                dir_bit | B_B
                            } else if (t as i32) < param {
                                dir_bit | B_D
                            } else {
                                dir_bit
                            }
                        }
                        7 => {
                            if t == 0 && !child_sonic.player.airborne {
                                jump_hold = param as u32;
                            }
                            if jump_hold > 0 {
                                jump_hold -= 1;
                                B_B
                            } else {
                                0
                            }
                        }
                        8 => dir_bit | B_D,
            _ => 0,
                    };
                    // Keep autopilot frame counter in sync
                    // even for fixed macros (its stall timers
                    // use absolute frames when it resumes).
                    if kind != 0 && kind != 1 {
                        child_auto.frame += 1;
                        child_auto.prev_bits = bits;
                    }
                    apply_bits(&mut child_sonic, bits);
                    child_sonic.tick();
                    inputs.push(bits);
                    let px = child_sonic.player.x_px();
                    if px > best_x { best_x = px; }
                    if child_sonic.player.rings > max_rings {
                        max_rings = child_sonic.player.rings;
                    }
                    if child_sonic.player.dead && !was_dead {
                        deaths += 1;
                    }
                    was_dead = child_sonic.player.dead;
                    if let Some(boss) = &child_sonic.boss {
                        if (boss.hits_left as i32) < boss_min {
                            boss_min = boss.hits_left as i32;
                        }
                    }
                    if prev_mode != 5 && child_sonic.flow.mode == 5 {
                        ss_entered = true;
                        rings_at_ss = max_rings;
                    }
                    if prev_mode == 5 && child_sonic.flow.mode != 5 {
                        ss_exited = true;
                        emeralds = child_sonic.flow.emeralds;
                    }
                    prev_mode = child_sonic.flow.mode;
                    t += 1;
                    if plan_completed(&child_sonic, start_zone, start_act, args.giant_ring, ss_exited) {
                        break;
                    }
                    if child_sonic.flow.mode == 8 || child_sonic.flow.mode == 1 || child_sonic.flow.mode == 3 {
                        break;
                    }
                }
                let mut child_path = node.path.clone();
                child_path.push((child_sonic.player.x_px(), child_sonic.player.y_px()));
                let mut child = PlanNode {
                    sonic: child_sonic,
                    auto: child_auto,
                    inputs,
                    deaths,
                    score: 0.0,
                    best_x,
                    boss_min_hits: boss_min,
                    ss_entered,
                    ss_exited,
                    emeralds,
                    rings_at_ss,
                    max_rings,
                    path: child_path,
                    wp_idx: node.wp_idx,
                };
                child.score = plan_score(&child, goal, goal_kind, &lamps, args.plan_rings_weight, args.giant_ring, &nav);
                let vkey = (
                    child.sonic.player.x_px() / 48,
                    child.sonic.player.y_px() / 48,
                    child.sonic.flow.mode,
                );
                let vc = visited.get(&vkey).copied().unwrap_or(0);
                child.score -= 260.0 * (vc as f64).sqrt();
                children.push(child);
            }
        }
        // Select next beam: dedupe by quantized position +
        // mode + grounded, keep best per key; then top by
        // score with a diversity reserve.
        children.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        // Dedupe identical quantized states (keep best).
        let mut deduped: Vec<PlanNode> = Vec::new();
        let mut seen: Vec<(i32, i32, u8, bool, i32, i32)> = Vec::new();
        for child in children {
            let key = (
                child.sonic.player.x_px() / 20,
                child.sonic.player.y_px() / 20,
                child.sonic.flow.mode,
                child.sonic.player.airborne,
                child.deaths as i32,
                child.sonic.player.rings as i32 / 10,
            );
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            deduped.push(child);
        }
        // Pool: unexpanded remainder + new children.
        // Top 3/4 by score; remaining slots by maximin
        // distance from already-selected positions, so
        // detour/waiting branches survive local optima.
        let mut pool: Vec<PlanNode> = beam.drain(expand_n..).collect();
        // Record expansions in the visited map.
        for node in beam.drain(..) {
            let vkey = (
                node.sonic.player.x_px() / 48,
                node.sonic.player.y_px() / 48,
                node.sonic.flow.mode,
            );
            *visited.entry(vkey).or_insert(0) += 1;
        }
        pool.extend(deduped);
        pool.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        let mut next_beam: Vec<PlanNode> = Vec::new();
        let mut rest: Vec<PlanNode> = Vec::new();
        let top_n = (pool_cap * 3 / 4).max(1);
        for child in pool {
            if child.score <= -1.0e11 && next_beam.len() >= 4 {
                continue;
            }
            if next_beam.len() < top_n {
                next_beam.push(child);
            } else {
                rest.push(child);
            }
        }
        while next_beam.len() < pool_cap && !rest.is_empty() {
            let mut best_i = 0usize;
            let mut best_d = -1.0f64;
            for (i, cand) in rest.iter().enumerate().take(240) {
                let cx = cand.sonic.player.x_px() as f64;
                let cy = cand.sonic.player.y_px() as f64;
                let mut min_d = 1.0e18f64;
                for sel in &next_beam {
                    let dx = cx - sel.sonic.player.x_px() as f64;
                    let dy = cy - sel.sonic.player.y_px() as f64;
                    let d = dx * dx + dy * dy;
                    if d < min_d { min_d = d; }
                }
                // Novelty with a score floor: prefer far
                // states that are not hopeless.
                let val = min_d.sqrt() + cand.score * 0.02;
                if val > best_d {
                    best_d = val;
                    best_i = i;
                }
            }
            next_beam.push(rest.remove(best_i));
        }
        beam = next_beam;
        seg_idx += 1;
        if seg_idx % 20 == 0 && !beam.is_empty() {
            let b = &beam[0];
            let bx = beam.iter().map(|n| n.best_x).max().unwrap_or(0);
            println!(
                "planner: seg {} frames {} beam {} best_score {:.0} top player ({},{}) best_x_beam {} deaths_top {} boss_min {} wall_s {:.1}",
                seg_idx, b.inputs.len(), beam.len(), b.score,
                b.sonic.player.x_px(), b.sonic.player.y_px(), bx,
                b.deaths, b.boss_min_hits, t0.elapsed().as_secs_f64()
            );
        }
        if let Some(b) = beam.first() {
            let key = (b.score, b.best_x, b.inputs.len());
            if best_ever.map(|e| key.0 > e.0).unwrap_or(true) {
                best_ever = Some(key);
            }
        }
    }
}

// Planner v2 (Task B, dev harness only): greedy macro
// selection with autopilot-rollout lookahead and a
// backtracking stack. At each decision, every macro is
// cloned, applied for one segment, then rolled out under
// the heuristic autopilot; the macro whose rollout ends
// best (nav distance, speed, deaths, completion) is
// executed on the real state. Snapshots every 16
// decisions allow backtracking with a tabu macro when
// progress stalls. Pad bits only; record replay-verified
// in full mode before any claim.

struct RollState {
    sonic: Sonic,
    auto: Autopilot,
    inputs: Vec<u8>,
    deaths: u32,
    best_x: i32,
    boss_min_hits: i32,
    ss_entered: bool,
    ss_exited: bool,
    emeralds: u8,
    rings_at_ss: u16,
    max_rings: u16,
    path: Vec<(i32, i32)>,
    wp_idx: usize,
    waypoints: Vec<(i32, i32)>,
}

impl RollState {
    fn node(&self) -> PlanNode {
        PlanNode {
            sonic: self.sonic.clone(),
            auto: self.auto.clone(),
            inputs: self.inputs.clone(),
            deaths: self.deaths,
            score: 0.0,
            best_x: self.best_x,
            boss_min_hits: self.boss_min_hits,
            ss_entered: self.ss_entered,
            ss_exited: self.ss_exited,
            emeralds: self.emeralds,
            rings_at_ss: self.rings_at_ss,
            max_rings: self.max_rings,
            path: self.path.clone(),
            wp_idx: self.wp_idx,
        }
    }
}

// Apply one macro (kind,param,dir) for seg frames, or
// autopilot for seg frames when kind==99. Returns inputs.
fn apply_macro(st: &mut RollState, kind: u8, param: i32, dir_bit: u8, seg: u32) {
    if kind == 1 {
        st.auto.attempt = st.auto.attempt.wrapping_add(param as u32);
    }
    let mut jump_hold: u32 = 0;
    let mut jumped = false;
    let mut was_dead = st.sonic.player.dead;
    let mut prev_mode = st.sonic.flow.mode;
    let mut t: u32 = 0;
    while t < seg {
        let bits: u8 = match kind {
            0 | 1 | 99 => st.auto.decide(&st.sonic),
            2 => dir_bit,
            3 | 4 | 9 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = match kind { 4 => 6, 9 => 22, _ => 14 };
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else {
                    dir_bit
                }
            }
            5 => if t % 4 < 2 { dir_bit } else { 0 },
            6 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 14;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    dir_bit | B_D
                } else {
                    dir_bit
                }
            }
            7 => {
                if t == 0 && !st.sonic.player.airborne {
                    jump_hold = param as u32;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    B_B
                } else {
                    0
                }
            }
            8 => dir_bit | B_D,
            10 => {
                // Jump in dir, reverse mid-air.
                if t == 0 && !st.sonic.player.airborne {
                    jump_hold = 14;
                }
                let rev = if dir_bit == B_R { B_L } else { B_R };
                let d = if (t as i32) < param { dir_bit } else { rev };
                if jump_hold > 0 {
                    jump_hold -= 1;
                    d | B_B
                } else {
                    d
                }
            }
            11 => dir_bit | B_U,
            13 => {
                // Bunny hop in dir.
                if !st.sonic.player.airborne && jump_hold == 0 {
                    jump_hold = 12;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else {
                    dir_bit
                }
            }
            15 => {
                // Run up, then roll.
                if (t as i32) < param {
                    dir_bit
                } else {
                    dir_bit | B_D
                }
            }
            16 => if (t as i32) < param { 0 } else { dir_bit },
            // replan-a: jump then neutral ride (wheel /
            // platform carry: holding dir walks off).
            18 | 19 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    if kind == 18 { dir_bit } else { 0 }
                } else {
                    0
                }
            }
            // replan-a: move then neutral ride.
            20 => if (t as i32) < param { dir_bit } else { 0 },
            17 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else {
                    dir_bit
                }
            }
            // v10 segment macros: tap dir then stay
            // (step onto button / platform edge and
            // wait for the mechanism), and jump-then-dir.
            21 => if (t as i32) < param { dir_bit } else { 0 },
            22 => {
                if t == 0 && !st.sonic.player.airborne {
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param { dir_bit | B_B } else { B_B }
                } else if (t as i32) >= param {
                    dir_bit
                } else {
                    0
                }
            }
            // v77 momentum gap macros (dev-only):
            // 23 back-run-jump: opposite for param/3,
            // then dir, jump (hold28) at param.
            // 24 slope-launch: hold dir, jump at
            // param with long hold, air-steer dir.
            // 25 spindash: charge param frames (down,
            // tap jump), release dir, jump 12f later.
            // 26 roll-jump long hold at param.
            23 | 24 | 26 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 28;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if kind == 23 && (t as i32) < param / 3 {
                    if dir_bit == B_R { B_L } else { B_R }
                } else if kind == 26 && (t as i32) < param {
                    dir_bit | B_D
                } else {
                    dir_bit
                }
            }
            25 => {
                if (t as i32) < param {
                    if t % 4 == 0 { B_D | B_B } else { B_D }
                } else {
                    if t as i32 >= param + 12 && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                        jumped = true;
                        jump_hold = 24;
                    }
                    if jump_hold > 0 {
                        jump_hold -= 1;
                        dir_bit | B_B
                    } else {
                        dir_bit
                    }
                }
            }
            // v80 mechanism macros (dev-only):
            // 27 push-then-stand: hold dir (push $33 /
            // walk onto $32), jump at param onto the
            // block/button, then neutral stand (button
            // held / $31 rises / $52 trigger).
            // 28 drop-reverse: opposite param/2, neutral
            // drop, then dir with jump (LZ1/LZ2 lower
            // chamber entry, SBZ1 shaft drop).
            // 29 wait-then-push: neutral param (button/
            // door/$52 phase), then sustained dir push
            // with no jump (through opened gate).
            27 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 18;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if jumped && !st.sonic.player.airborne {
                    0
                } else if jumped {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            28 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 24;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param / 2 {
                    opp
                } else if (t as i32) < param {
                    0
                } else {
                    dir_bit
                }
            }
            29 => if (t as i32) < param { 0 } else { dir_bit },
            // v81 mechanism macros (dev-only):
            // 30 push-jump-stand-east: sustained dir
            // push ($33 onto $32 MZ1/MZ3), jump at
            // param onto block/button, neutral stand
            // while $31 rises, then dir again.
            // 31 spring-steer-drop: dir into spring
            // (LZ2 $41 west launch), opposite air
            // steer, neutral drop, dir on landing.
            // 32 ride-wait-jump: neutral ride param
            // ($52/$30/$61/$53/$6D phase), jump dir.
            // 33 drop-under: opposite param, neutral
            // drop, sustained dir under wall/pit
            // (LZ1 lamp pit, SBZ1 west, MZ1 $30 west).
            30 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 22;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if jumped && !st.sonic.player.airborne && (t as i32) < param + 70 {
                    0
                } else {
                    dir_bit
                }
            }
            31 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if (t as i32) < param {
                    dir_bit
                } else if st.sonic.player.airborne && (t as i32) < param + 36 {
                    opp
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            32 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else {
                    dir_bit
                }
            }
            33 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 40 && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 20;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    opp
                } else if (t as i32) < param + 40 {
                    0
                } else {
                    dir_bit
                }
            }
            // v82 mechanism macros (dev-only):
            // 34 climb-step: dir run, jump at param,
            // opposite air-steer briefly (land on
            // $2f/$31 step above wall MZ1 3936,920,
            // $46 steps MZ3 1424,1408), then dir.
            // 35 spoke-ride: wait param ($57 spoke /
            // $56 LZ1 3920,896 phase), jump dir long
            // hold, neutral ride, dir on landing.
            // 36 waypoint-ride: neutral param ($6f
            // SBZ1 7040,1536 / $53 / $63 conveyor
            // carry), tap dir, neutral, jump dir.
            // 37 spring-rebound: opposite run-up
            // param, dir jump, opposite air steer
            // (LZ2 west spring1528,496 rebound east,
            // LZ1 lamp pit, SBZ1 upper6752).
            34 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) < param + 14 { dir_bit | B_B } else { opp | B_B }
                } else if jumped && st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            35 => {
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 28;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            36 => {
                if t as i32 >= param + 50 && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 24;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if (t as i32) < param + 10 {
                    dir_bit
                } else if (t as i32) < param + 50 {
                    0
                } else {
                    dir_bit
                }
            }
            37 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 24;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) < param + 12 { dir_bit | B_B } else { opp | B_B }
                } else if (t as i32) < param {
                    opp
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            // v83 mechanism macros (dev-only):
            // 38 gate-wait-hop: wait param, short hop
            // dir, neutral settle, long dir jump
            // ($57/$61 LZ1, $52 MZ3 shaft phase).
            // 39 wall-steer-hop: dir run jump at param,
            // opp steer, land, dir (MZ1 $2f3936,920
            // climb, SBZ1 $53 steps).
            // 40 drop-catch: opp param, neutral drop,
            // dir catch jump (LZ1 lamp pit east,
            // LZ2 $0C south, SBZ1 upper6752).
            // 41 ride-exit: neutral param ($6f/$53/
            // conveyor carry), opp tap, long dir jump.
            38 => {
                if t as i32 >= param + 50 && jump_hold == 0 && !st.sonic.player.airborne {
                    jump_hold = 28;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if (t as i32) < param + 12 {
                    dir_bit | B_B
                } else if (t as i32) < param + 50 {
                    0
                } else {
                    dir_bit
                }
            }
            39 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) < param + 10 { dir_bit | B_B } else { opp | B_B }
                } else if jumped && st.sonic.player.airborne {
                    opp
                } else if jumped && (t as i32) < param + 80 {
                    0
                } else {
                    dir_bit
                }
            }
            40 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 60 && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    opp
                } else if (t as i32) < param + 60 {
                    0
                } else {
                    dir_bit
                }
            }
            41 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 30 && jump_hold == 0 && !st.sonic.player.airborne && !jumped {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if (t as i32) < param + 30 {
                    opp
                } else {
                    dir_bit
                }
            }
            // v84 mechanism macros (dev-only):
            // 42 double-hop climb: dir run, hop at
            // param onto step, neutral settle on
            // landing, second long dir jump (MZ1
            // $2f3936,920->$46 4112,976, MZ3 $52
            // 1296,1464->$46 1424,1408 shaft).
            // 43 bounce-steer: wait param, neutral
            // jump, late dir air-steer, neutral
            // drop, dir (LZ1 $57 3920,896 spoke /
            // $61 4176,816 flipper bounce).
            // 44 roll-drop-catch: roll dir param,
            // neutral drop, opp catch, dir jump
            // (LZ2 spring1525 south $0C1224,1056,
            // SBZ1 $53 7520,1384 collapsing east).
            // 45 stand-phase-exit: neutral param
            // (button4336,616 / $0C / key8080,780
            // phase), dir tap, neutral hold, long
            // dir jump exit.
            42 => {
                if t as i32 >= param + 64 && jump_hold == 0 && !st.sonic.player.airborne {
                    jump_hold = 30;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    dir_bit
                } else if jumped && !st.sonic.player.airborne
                    && (t as i32) < param + 64
                {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            43 => {
                if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) < param + 14 { B_B } else { dir_bit | B_B }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            44 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 70 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    dir_bit | B_D
                } else if (t as i32) < param + 35 {
                    0
                } else if (t as i32) < param + 70 {
                    opp
                } else {
                    dir_bit
                }
            }
            45 => {
                if t as i32 >= param + 80 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if (t as i32) < param + 12 {
                    dir_bit
                } else if (t as i32) < param + 80 {
                    0
                } else {
                    dir_bit
                }
            }
            // v85 mechanism macros (dev-only):
            // 46 momentum-gap: opp back-run param,
            // dir build, roll, late long dir jump
            // (LZ2 gap1280-1536, MZ1 upper gap
            // 3600-3968, SBZ1 slope-plateau8181).
            // 47 spoke-ride-exit: neutral param
            // (spoke phase), dir jump, neutral
            // air, dir (LZ1 $57 3920,896->$61).
            // 48 collapsing-run: dir run, jump at
            // param, dir throughout, second jump
            // on landing (SBZ1 $53 7520,1384 east,
            // MZ3 upper floor east).
            // 49 upper-floor-hop: dir run param,
            // short hop, dir run, long jump
            // (MZ1 $2f3520,744, MZ3 $52/$46 east).
            46 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 90 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    opp
                } else if (t as i32) < param + 55 {
                    dir_bit
                } else if (t as i32) < param + 90 {
                    dir_bit | B_D
                } else {
                    dir_bit
                }
            }
            47 => {
                if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 28;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            48 => {
                if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne
                {
                    jump_hold = 24;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else {
                    dir_bit
                }
            }
            49 => {
                if t as i32 >= param + 70 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 30;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 12;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else {
                    dir_bit
                }
            }
            // v86 mechanism macros (dev-only):
            // 50 gap-roll-launch: opp param, dir
            // roll build, jump, neutral air steer
            // (MZ1 gap384, LZ2 west gap, SBZ1 slope).
            // 51 spoke-button: wait param, dir jump,
            // opp air brake, dir land (LZ1 $57->$61
            // ->button4336, MZ3 $52->$46).
            // 52 west-spring-rebound: dir param,
            // neutral jump, opp steer, dir (LZ2
            // spring1528 west launch, SBZ1 upper).
            // 53 plateau-climb: short hop, dir run,
            // long jump, repeat hop (SBZ1 wall8181,
            // MZ1 band752, MZ3 shaft1195).
            50 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 80 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 32;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    opp
                } else if (t as i32) < param + 45 {
                    dir_bit
                } else if (t as i32) < param + 80 {
                    dir_bit | B_D
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            51 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            52 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 22;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    B_B
                } else if (t as i32) < param {
                    dir_bit
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            53 => {
                if t as i32 >= param + 60 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 28;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 10;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else {
                    dir_bit
                }
            }
            // v87 mechanism macros (dev-only):
            // 54 band-gap: opp back-run, dir run+roll,
            // late long jump, dir air (MZ1 elite3253,716
            // nav14 gap384 band752, LZ2 spring gap).
            // 55 spoke-climb: stand param, opp short hop,
            // dir long jump, opp air brake (LZ1 trace
            // 3893,896 $57->$61, MZ3 $52->$46).
            // 56 spring-under: dir, roll, neutral jump,
            // opp steer, dir land (LZ2 spring1517 nav45,
            // SBZ1 wall8181 trace1177 climb).
            // 57 shaft-stand: dir tap, neutral stand
            // param, dir long jump, neutral air, dir
            // (MZ3 ckpt833 shaft1195, LZ1 button4336).
            54 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 95 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 34;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param / 2 {
                    opp
                } else if (t as i32) < param + 60 {
                    dir_bit
                } else if (t as i32) < param + 95 {
                    dir_bit | B_D
                } else {
                    dir_bit
                }
            }
            55 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 55 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 30;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 10;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) >= param + 55 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            56 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 35 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    B_B
                } else if (t as i32) < param {
                    dir_bit
                } else if (t as i32) < param + 35 {
                    dir_bit | B_D
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            57 => {
                if t as i32 >= param + 20 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 32;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 20 {
                    dir_bit
                } else if (t as i32) < param + 20 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v88 mechanism macros (dev-only):
            // 58 climb-ledge: opp back-run, dir run,
            // short hop, dir run, late long jump
            // (SBZ1 reached8175,907 ->8213,744 ledge,
            // MZ1 elite3253,716 gap384 band752).
            // 59 pit-cross: stand param, dir roll,
            // neutral jump, opp air brake, dir land
            // (LZ1 ckpt3891 trace3892,881 lamp pit).
            // 60 spring-east: dir tap, neutral stand,
            // dir long jump, repeat hop on landing
            // (LZ2 spring1517 nav45 ->1700,480).
            // 61 shaft-east: opp tap, dir run, jump,
            // neutral air, dir repeat hop (MZ3
            // ckpt833 shaft1195 ->1768,1448).
            58 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 85 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 34;
                } else if t as i32 >= param + 40 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 9;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param / 2 {
                    opp
                } else {
                    dir_bit
                }
            }
            59 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 30 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 28;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    B_B
                } else if (t as i32) < param {
                    0
                } else if (t as i32) < param + 30 {
                    dir_bit | B_D
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            60 => {
                if t as i32 >= param + 70 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 24;
                } else if t as i32 >= param + 15 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 32;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 15 {
                    dir_bit
                } else if (t as i32) < param + 15 {
                    0
                } else {
                    dir_bit
                }
            }
            61 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 75 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 28;
                } else if t as i32 >= param + 25 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 12 {
                    opp
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v89 mechanism macros (dev-only):
            // 62 gap-ride: stand param, dir short hop,
            // neutral ride, dir long jump, repeat hop
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 63 lamp-climb: opp tap, neutral stand,
            // dir jump, opp air brake, dir repeat
            // (LZ1 ckpt3891 trace3892,881 lamp pit).
            // 64 spring-arc: dir roll, neutral long
            // jump, dir late air, repeat on landing
            // (LZ2 spring1517 nav45 ->1700,480).
            // 65 ledge-stand: dir run, short hop,
            // neutral stand param, dir long jump
            // (MZ3 ckpt833 shaft1195, SBZ1 final
            // 8181,953 ledge).
            62 => {
                if t as i32 >= param + 110 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 30;
                } else if t as i32 >= param + 45 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 34;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jump_hold = 8;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else if (t as i32) < param + 45 {
                    0
                } else {
                    dir_bit
                }
            }
            63 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 90 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 26;
                } else if t as i32 >= param + 20 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 32;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 10 {
                    opp
                } else if (t as i32) < param + 20 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            64 => {
                if t as i32 >= param + 80 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 22;
                } else if t as i32 >= param + 25 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 36;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    B_B
                } else if (t as i32) < param + 25 {
                    dir_bit | B_D
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            65 => {
                if t as i32 >= param + 70 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 34;
                } else if t as i32 >= 30 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 10;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 30 {
                    dir_bit
                } else if (t as i32) < param + 70 {
                    0
                } else {
                    dir_bit
                }
            }
            // v90 mechanism macros (dev-only):
            // 66 band-stand: opp run-up, dir run,
            // neutral stand, dir long jump, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 67 spoke-drop: stand param, dir jump,
            // neutral drop, opp late jump, dir
            // (LZ1 ckpt3891 trace3892,881 lamp pit,
            // MZ3 ckpt833 shaft1195).
            // 68 spring-late: dir roll, stand param,
            // dir long jump, neutral, repeat jump
            // (LZ2 spring1517 nav45 ->1700,480).
            // 69 shaft-ledge: dir run, short hop,
            // opp tap, neutral stand, dir jump
            // (MZ3 shaft1195, SBZ1 final8181,953).
            66 => {
                if t as i32 >= param + 125 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 30;
                } else if t as i32 >= param + 55 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 36;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    if dir_bit == B_R { B_L } else { B_R }
                } else if (t as i32) < param + 55 {
                    dir_bit
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            67 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 115 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 24;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) >= param + 115 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            68 => {
                if t as i32 >= param + 105 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 26;
                } else if t as i32 >= param + 30 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 38;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 30 {
                    dir_bit | B_D
                } else if (t as i32) < param + 30 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            69 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 85 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 32;
                } else if t as i32 >= 25 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 12;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 25 {
                    dir_bit
                } else if (t as i32) < 45 {
                    opp
                } else if (t as i32) < param + 85 {
                    0
                } else {
                    dir_bit
                }
            }
            // v91 mechanism macros (dev-only):
            // 70 ride-stand: stand param, dir jump,
            // neutral ride, repeat jump on landing
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 71 button-drop: dir run, neutral drop
            // param, opp jump, dir repeat (LZ1
            // ckpt3891 pad4341,595 deaths1 button).
            // 72 spring-early: dir roll, early dir
            // jump, opp air brake, repeat jump
            // (LZ2 spring1517 nav45 ->1700,480).
            // 73 shaft-hop: opp tap, stand param,
            // dir long jump, neutral, repeat
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            70 => {
                if t as i32 >= param + 140 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 32;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else if (t as i32) < param + 140 {
                    0
                } else {
                    dir_bit
                }
            }
            71 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 130 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 28;
                } else if t as i32 >= param + 15 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 26;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 130 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 15 {
                    dir_bit
                } else if (t as i32) < param + 15 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            72 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 95 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 30;
                } else if t as i32 >= param + 20 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 34;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 20 {
                    dir_bit | B_D
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            73 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 120 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 30;
                } else if t as i32 >= param + 12 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 34;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 12 {
                    opp
                } else if (t as i32) < param + 12 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v92 mechanism macros (dev-only):
            // 74 gap-wait: opp run-up, stand param,
            // dir long jump, neutral air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 75 pit-stand: dir hop, stand param,
            // opp jump, dir repeat (LZ1 ckpt3891
            // pad4341,595 deaths1, MZ3 shaft1195).
            // 76 spring-roll: dir roll, stand param,
            // early dir jump, opp brake, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 77 ledge-hop: stand param, dir jump,
            // opp tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            74 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 150 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 34;
                } else if t as i32 >= param + 40 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 36;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 40 {
                    opp
                } else if (t as i32) < param + 40 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            75 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 140 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 30;
                } else if t as i32 >= param + 18 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 28;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 140 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 18 {
                    dir_bit
                } else if (t as i32) < param + 18 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            76 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 105 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 32;
                } else if t as i32 >= param + 28 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 36;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 28 {
                    dir_bit | B_D
                } else if (t as i32) < param + 28 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            77 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 130 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 32;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 34;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 20 && (t as i32) < param + 130 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v93 mechanism macros (dev-only):
            // 78 band-wait: opp run-up, stand param,
            // dir long jump, neutral air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 79 lamp-stand: dir hop, stand param,
            // opp jump, dir repeat (LZ1 ckpt3891
            // pad4341,595 deaths1, MZ3 shaft1195).
            // 80 spring-hop: dir roll, stand param,
            // early dir jump, opp brake, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 81 shaft-stand2: stand param, dir jump,
            // opp tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            78 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 160 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 36;
                } else if t as i32 >= param + 45 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 38;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 45 {
                    opp
                } else if (t as i32) < param + 45 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            79 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 150 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 32;
                } else if t as i32 >= param + 20 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 30;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 150 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 20 {
                    dir_bit
                } else if (t as i32) < param + 20 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            80 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 115 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 34;
                } else if t as i32 >= param + 30 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 38;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 30 {
                    dir_bit | B_D
                } else if (t as i32) < param + 30 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            81 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 140 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 34;
                } else if t as i32 >= param + 0 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 36;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 22 && (t as i32) < param + 140 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }

            // v94 mechanism macros (dev-only):
            // 82 gap-stand2: opp run-up, stand param,
            // dir long jump, neutral air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 83 button-stand: dir hop, stand param,
            // opp jump, dir repeat (LZ1 ckpt3891
            // pad4341,595 deaths1, MZ3 shaft1195).
            // 84 spring-stand: dir roll, stand param,
            // early dir jump, opp brake, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 85 shaft-wait: stand param, dir jump,
            // opp tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            82 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 175 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 38;
                } else if t as i32 >= param + 50 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 40;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 50 {
                    opp
                } else if (t as i32) < param + 50 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            83 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 165 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 34;
                } else if t as i32 >= param + 22 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 32;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 165 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 22 {
                    dir_bit
                } else if (t as i32) < param + 22 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            84 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 125 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 36;
                } else if t as i32 >= param + 32 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 40;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 32 {
                    dir_bit | B_D
                } else if (t as i32) < param + 32 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            85 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 155 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 36;
                } else if t as i32 >= param + 0 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 38;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 24 && (t as i32) < param + 155 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 0 {
                    0
                } else if (t as i32) < param + 0 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v95 mechanism macros (dev-only):
            // 86 gap-stand3: opp run-up, stand param,
            // dir long jump, dir air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 87 button-stand2: dir hop, stand param,
            // opp jump, neutral, dir repeat (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 88 spring-stand2: dir roll, stand param,
            // dir jump, opp air, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 89 shaft-wait2: stand param, dir jump,
            // opp tap air, dir ground, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            86 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 185 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 38;
                } else if t as i32 >= param + 55 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 42;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 55 {
                    opp
                } else if (t as i32) < param + 55 {
                    0
                } else {
                    dir_bit
                }
            }
            87 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 175 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 36;
                } else if t as i32 >= param + 26 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 34;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 175 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 26 {
                    dir_bit
                } else if (t as i32) < param + 26 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            88 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 135 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 38;
                } else if t as i32 >= param + 36 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 42;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 36 {
                    dir_bit | B_D
                } else if (t as i32) < param + 36 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            89 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 165 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 38;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 40;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 28 && (t as i32) < param + 165 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v96 mechanism macros (dev-only):
            // 90 gap-stand4: opp run-up, stand param,
            // dir long jump, opp air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 91 button-stand3: dir hop, stand param,
            // opp jump, neutral, dir repeat (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 92 spring-stand3: dir roll, stand param,
            // dir jump, opp air, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 93 shaft-wait3: stand param, dir jump,
            // opp tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            90 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 195 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 40;
                } else if t as i32 >= param + 60 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 44;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 60 {
                    opp
                } else if (t as i32) < param + 60 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            91 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 185 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 38;
                } else if t as i32 >= param + 30 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 36;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 185 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 30 {
                    dir_bit
                } else if (t as i32) < param + 30 {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            92 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 145 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 40;
                } else if t as i32 >= param + 40 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 44;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 40 {
                    dir_bit | B_D
                } else if (t as i32) < param + 40 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            93 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 175 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 40;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 42;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 32 && (t as i32) < param + 175 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v97 mechanism macros (dev-only):
            // 94 gap-stand5: opp run-up, stand param,
            // dir long jump, dir air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 95 button-stand4: dir run, stand param,
            // opp jump, dir, repeat (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 96 spring-stand4: dir roll, stand param,
            // dir jump, neutral air, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 97 shaft-wait4: stand param, opp jump,
            // dir tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            94 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 205 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 42;
                } else if t as i32 >= param + 65 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 46;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 65 {
                    opp
                } else if (t as i32) < param + 65 {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            95 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 195 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 40;
                } else if t as i32 >= param + 35 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 38;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 195 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 35 {
                    dir_bit
                } else if (t as i32) < param + 35 {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            96 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 155 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 42;
                } else if t as i32 >= param + 45 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 46;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 45 {
                    dir_bit | B_D
                } else if (t as i32) < param + 45 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            97 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 185 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 42;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 44;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 36 && (t as i32) < param + 185 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v98 mechanism macros (dev-only; 99 is
            // autopilot kind, skipped):
            // 98 gap-stand6: opp run-up, stand param,
            // dir long jump, opp air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 100 button-stand5: dir run, stand param,
            // opp jump, dir, repeat (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 101 spring-stand5: dir roll, stand param,
            // dir jump, neutral air, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 102 shaft-wait5: stand param, opp jump,
            // dir tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            98 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 215 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 44;
                } else if t as i32 >= param + 70 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 48;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 70 {
                    opp
                } else if (t as i32) < param + 70 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            100 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 205 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 42;
                } else if t as i32 >= param + 40 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 40;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 205 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 40 {
                    dir_bit
                } else if (t as i32) < param + 40 {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            101 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 165 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 44;
                } else if t as i32 >= param + 50 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 48;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 50 {
                    dir_bit | B_D
                } else if (t as i32) < param + 50 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            102 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 195 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 44;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 46;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 38 && (t as i32) < param + 195 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v99 mechanism macros (dev-only):
            // 103 gap-stand7: opp run-up, stand param,
            // dir long jump, opp air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 104 button-stand6: dir run, stand param,
            // opp jump, dir, repeat (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 105 spring-stand6: dir roll, stand param,
            // dir jump, neutral air, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 106 shaft-wait6: stand param, opp jump,
            // dir tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            103 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 225 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 44;
                } else if t as i32 >= param + 75 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 48;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 75 {
                    opp
                } else if (t as i32) < param + 75 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            104 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 215 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 42;
                } else if t as i32 >= param + 45 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 40;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 215 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 45 {
                    dir_bit
                } else if (t as i32) < param + 45 {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            105 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 175 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 44;
                } else if t as i32 >= param + 55 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 48;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 55 {
                    dir_bit | B_D
                } else if (t as i32) < param + 55 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            106 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 205 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 44;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 46;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 40 && (t as i32) < param + 205 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v100 mechanism macros (dev-only):
            // 107 gap-stand8: opp run-up, stand param,
            // dir long jump, opp air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 108 button-stand7: dir run, stand param,
            // opp jump, dir, repeat (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 109 spring-stand7: dir roll, stand param,
            // dir jump, neutral air, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 110 shaft-wait7: stand param, opp jump,
            // dir tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            107 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 235 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 46;
                } else if t as i32 >= param + 80 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 50;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 80 {
                    opp
                } else if (t as i32) < param + 80 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            108 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 225 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 44;
                } else if t as i32 >= param + 50 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 42;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 225 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 50 {
                    dir_bit
                } else if (t as i32) < param + 50 {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            109 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 185 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 46;
                } else if t as i32 >= param + 60 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 50;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 60 {
                    dir_bit | B_D
                } else if (t as i32) < param + 60 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            110 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 215 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 46;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 48;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 42 && (t as i32) < param + 215 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }
            // v101 mechanism macros (dev-only):
            // 111 gap-stand9: opp run-up, stand param,
            // dir long jump, opp air, repeat
            // (MZ1 3253,716 nav14 gap384 band752,
            // SBZ1 8175,907 ->8213,744).
            // 112 button-stand8: dir run, stand param,
            // opp jump, dir, repeat (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 113 spring-stand8: dir roll, stand param,
            // dir jump, neutral air, repeat
            // (LZ2 spring1517 nav45 ->1700,480).
            // 114 shaft-wait8: stand param, opp jump,
            // dir tap air, neutral, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            111 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 245 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 48;
                } else if t as i32 >= param + 85 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 52;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 85 {
                    opp
                } else if (t as i32) < param + 85 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            112 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 235 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 46;
                } else if t as i32 >= param + 55 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 44;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 235 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 55 {
                    dir_bit
                } else if (t as i32) < param + 55 {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            113 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 195 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 48;
                } else if t as i32 >= param + 65 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 52;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 65 {
                    dir_bit | B_D
                } else if (t as i32) < param + 65 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            114 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 225 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 48;
                } else if t as i32 >= param && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 50;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 44 && (t as i32) < param + 225 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }

            // v102 mechanism macros (dev-only):
            // 115 gap-ride10: opp run-up, stand param,
            // dir walk (ride $2f), late jump, opp air
            // (MZ1 3253,716 nav14 gap384 $2f3296/3520,744,
            // SBZ1 8175,907 ->8213,744).
            // 116 button-ride9: dir run, stand param,
            // opp jump, dir walk, late jump (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 117 spring-ride9: dir roll, stand param,
            // dir walk, late jump, neutral air
            // (LZ2 spring1517 nav45 ->1700,480).
            // 118 shaft-ride9: stand param, dir walk,
            // opp jump, dir air, repeat jump
            // (MZ3 ckpt833 shaft1195 pad986,1260).
            115 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 330 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 50;
                } else if t as i32 >= param + 170 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 54;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 70 {
                    opp
                } else if (t as i32) < param + 70 {
                    0
                } else if st.sonic.player.airborne {
                    opp
                } else {
                    dir_bit
                }
            }
            116 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 310 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 48;
                } else if t as i32 >= param + 60 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 46;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 310 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 60 {
                    dir_bit
                } else if (t as i32) < param + 60 {
                    0
                } else {
                    dir_bit
                }
            }
            117 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 270 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 50;
                } else if t as i32 >= param + 150 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 54;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 70 {
                    dir_bit | B_D
                } else if (t as i32) < param + 70 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            118 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 300 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 50;
                } else if t as i32 >= param + 90 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 52;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 138 && (t as i32) < param + 300 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    0
                } else {
                    dir_bit
                }
            }

            // v103 mechanism macros (dev-only, seg-scale
            // params 0..32 so they actually enter p5 at
            // seg 4..60; v102 k>=55 mostly never did):
            // 119 gap-ride11: opp step, stand param,
            // dir walk (ride $2f), jump param+22, dir
            // air, repeat jump param+48 (MZ1 3253,716
            // nav14 gap384 $2f3296/3520,744, SBZ1
            // 8175,907 ->8213,744).
            // 120 button-ride10: dir run, stand param,
            // opp jump param+10, dir walk (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 121 spring-ride10: dir roll, stand param,
            // dir walk, jump param+20, neutral air
            // (LZ2 spring1517 nav45 ->1700,480).
            // 122 shaft-ride10: stand param, dir walk,
            // opp jump param+12, dir air, repeat jump
            // param+44 (MZ3 ckpt833 shaft1195
            // pad986,1260).
            119 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 48 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 16;
                } else if t as i32 >= param + 22 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 18;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 5 {
                    opp
                } else if (t as i32) < param + 5 {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }
            120 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 42 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 16;
                } else if t as i32 >= param + 10 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 14;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 42 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 8 {
                    dir_bit
                } else if (t as i32) < param + 8 {
                    0
                } else {
                    dir_bit
                }
            }
            121 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 46 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 16;
                } else if t as i32 >= param + 20 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 18;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 10 {
                    dir_bit | B_D
                } else if (t as i32) < param + 10 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            122 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 44 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 16;
                } else if t as i32 >= param + 12 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 28 && (t as i32) < param + 44 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else if st.sonic.player.airborne {
                    dir_bit
                } else {
                    dir_bit
                }
            }

            // v104 mechanism macros (dev-only, seg-scale
            // params 1..38, timings offset +2 vs v103):
            // 123 gap-ride12: opp step, stand param,
            // dir walk (ride $2f), jump param+24, dir
            // air, repeat jump param+52 (MZ1 3253,716
            // nav14 gap384, SBZ1 8175,907 ->8213,744).
            // 124 button-ride11: dir run, stand param,
            // opp jump param+12, dir walk (LZ1
            // ckpt3891 pad4341,595 deaths1).
            // 125 spring-ride11: dir roll, stand param,
            // dir walk, jump param+22, neutral air
            // (LZ2 spring1517 nav45 ->1700,480).
            // 126 shaft-ride11: stand param, dir walk,
            // opp jump param+14, dir air, repeat jump
            // param+48 (MZ3 ckpt833 shaft1195 nav94).
            123 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 52 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 24 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 20;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 6 {
                    opp
                } else if (t as i32) < param + 6 {
                    0
                } else {
                    dir_bit
                }
            }
            124 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 46 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 12 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 46 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 9 {
                    dir_bit
                } else if (t as i32) < param + 9 {
                    0
                } else {
                    dir_bit
                }
            }
            125 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 50 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 22 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 20;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 11 {
                    dir_bit | B_D
                } else if (t as i32) < param + 11 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            126 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 48 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 14 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 18;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 31 && (t as i32) < param + 48 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else {
                    dir_bit
                }
            }

            // v105 mechanism macros (dev-only, seg-fit
            // timings: v104 repeat jumps at param+48..52
            // never fired in seg<=45 lanes; compressed so
            // first+repeat jumps land inside seg 4..60):
            // 127 gap-ride13: opp step, stand param,
            // dir walk (ride $2f), jump param+10, dir
            // air, repeat jump param+22 (MZ1 3253,716
            // nav14 gap384, SBZ1 8175,907 ->8213,744).
            // 128 button-ride12: dir run, stand param,
            // opp jump param+8, dir walk, repeat
            // param+20 (LZ1 ckpt3891 pad4341 deaths1).
            // 129 spring-ride12: dir roll, stand param,
            // dir walk, jump param+12, neutral air,
            // repeat param+24 (LZ2 spring1517 nav45).
            // 130 shaft-ride12: stand param, dir walk,
            // opp jump param+7, dir air, repeat jump
            // param+19 (MZ3 ckpt833 shaft1195 nav94).
            127 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 22 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 10 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 20;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 3 {
                    opp
                } else if (t as i32) < param + 3 {
                    0
                } else {
                    dir_bit
                }
            }
            128 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 20 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 8 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 20 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 5 {
                    dir_bit
                } else if (t as i32) < param + 5 {
                    0
                } else {
                    dir_bit
                }
            }
            129 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 24 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 12 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 20;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 6 {
                    dir_bit | B_D
                } else if (t as i32) < param + 6 {
                    0
                } else if st.sonic.player.airborne {
                    let _ = opp;
                    0
                } else {
                    dir_bit
                }
            }
            130 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 19 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 18;
                } else if t as i32 >= param + 7 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 18;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) >= param + 13 && (t as i32) < param + 19 {
                        dir_bit | B_B
                    } else {
                        opp | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else {
                    dir_bit
                }
            }


            // v106 mechanism macros (dev-only, lane-fit:
            // chain lanes seg4/10/14/20, VOFF4 seg6/8/12/30;
            // v105 repeat param+19..24 unreachable in most
            // lanes, compressed to param+12..15):
            // 131 gap-ride14: dir step, neutral ride param,
            // jump param+4, repeat param+13 (MZ1 3253,716
            // nav14 gap384, SBZ1 8175,907 ->8213,744).
            // 132 button-ride13: neutral param, opp jump
            // param+3, dir walk, repeat param+12 (LZ1
            // ckpt3891 pad4341 deaths1).
            // 133 spring-ride13: dir roll, neutral param,
            // dir jump param+6, opp air, repeat param+15
            // (LZ2 spring1517 nav45).
            // 134 shaft-ride13: opp step, neutral param,
            // dir jump param+5, neutral air, repeat
            // param+14 (MZ3 ckpt833 shaft1195 nav94/108).
            131 => {
                if t as i32 >= param + 13 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 14;
                } else if t as i32 >= param + 4 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    dir_bit | B_B
                } else if (t as i32) < 2 {
                    dir_bit
                } else if (t as i32) < param + 2 {
                    0
                } else {
                    dir_bit
                }
            }
            132 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 12 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 14;
                } else if t as i32 >= param + 3 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 12;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if jumped && (t as i32) < param + 12 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < param {
                    0
                } else {
                    dir_bit
                }
            }
            133 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 15 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 14;
                } else if t as i32 >= param + 6 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 16;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) < param + 15 {
                        opp | B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 4 {
                    dir_bit | B_D
                } else if (t as i32) < param + 4 {
                    0
                } else {
                    dir_bit
                }
            }
            134 => {
                let opp = if dir_bit == B_R { B_L } else { B_R };
                if t as i32 >= param + 14 && jump_hold == 0
                    && !st.sonic.player.airborne && jumped
                {
                    jump_hold = 14;
                } else if t as i32 >= param + 5 && jump_hold == 0
                    && !st.sonic.player.airborne && !jumped
                {
                    jumped = true;
                    jump_hold = 15;
                }
                if jump_hold > 0 {
                    jump_hold -= 1;
                    if (t as i32) < param + 14 {
                        B_B
                    } else {
                        dir_bit | B_B
                    }
                } else if (t as i32) < 3 {
                    opp
                } else if (t as i32) < param + 3 {
                    0
                } else {
                    dir_bit
                }
            }

            _ => 0,
        };
        if kind != 0 && kind != 1 && kind != 99 {
            st.auto.frame += 1;
            st.auto.prev_bits = bits;
        }
        apply_bits(&mut st.sonic, bits);
        st.sonic.tick();
        st.inputs.push(bits);
        let px = st.sonic.player.x_px();
        if px > st.best_x { st.best_x = px; }
        while st.wp_idx < st.waypoints.len() {
            let (wx, wy) = st.waypoints[st.wp_idx];
            // v10: tighter advance; the old 112x160
            // box let wall-trap states (MZ1 3957,852
            // vs wp 4100,730) claim waypoints they
            // never reached, inflating elite progress.
            if ((px - wx).abs() < 72
                && (st.sonic.player.y_px() - wy).abs() < 112)
                || (!WP_STRICT.load(std::sync::atomic::Ordering::Relaxed)
                    && px > wx + 192
                    && (st.sonic.player.y_px() - wy).abs() < 112)
            {
                st.wp_idx += 1;
            } else {
                break;
            }
        }
        if st.sonic.player.rings > st.max_rings {
            st.max_rings = st.sonic.player.rings;
        }
        if st.sonic.player.dead && !was_dead {
            st.deaths += 1;
        }
        was_dead = st.sonic.player.dead;
        if let Some(boss) = &st.sonic.boss {
            if (boss.hits_left as i32) < st.boss_min_hits {
                st.boss_min_hits = boss.hits_left as i32;
            }
        }
        if prev_mode != 5 && st.sonic.flow.mode == 5 {
            st.ss_entered = true;
            st.rings_at_ss = st.max_rings;
        }
        if prev_mode == 5 && st.sonic.flow.mode != 5 {
            st.ss_exited = true;
            st.emeralds = st.sonic.flow.emeralds;
        }
        prev_mode = st.sonic.flow.mode;
        t += 1;
    }
    st.path.push((st.sonic.player.x_px(), st.sonic.player.y_px()));
}

pub fn run_planner2(args: &Args, mut sonic: Sonic) {
    let start_zone = sonic.flow.zone;
    let start_act = sonic.flow.act;
    let (goal, goal_kind, lamps) = plan_goal(&sonic, args.giant_ring);
    // Route hints: lampposts in x order plus manual
    // --plan-wp "x,y;x,y" subgoals. Nav field per
    // subgoal; scoring targets the current subgoal.
    let mut waypoints: Vec<(i32, i32)> = if args.plan_no_wp { Vec::new() } else { lamps.clone() };
    for part in args.plan_wp.split(';') {
        let mut it = part.split(',');
        if let (Some(x), Some(y)) = (it.next(), it.next()) {
            if let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>()) {
                waypoints.push((x, y));
            }
        }
    }
    waypoints.sort();
    waypoints.dedup();
    let mut navs: Vec<NavField> = Vec::new();
    for wp in &waypoints {
        navs.push(NavField::build(&sonic, *wp));
    }
    navs.push(NavField::build(&sonic, goal));
    let nav = &navs[navs.len() - 1];
    println!(
        "planner2: zone {} act {} goal ({},{}) kind {} nav_start {:?} beam(rollout) {} seg {} max {} giant_ring {} waypoints {:?}",
        start_zone, start_act, goal.0, goal.1, goal_kind,
        nav.dist_at(sonic.player.x_px(), sonic.player.y_px()),
        args.plan_beam, args.plan_seg, args.plan_max, args.giant_ring as u8,
        waypoints
    );
    sonic.dev_fast = true;
    let mut auto0 = Autopilot::new();
    auto0.giant_ring = args.giant_ring;
    let mut pre: Vec<u8> = Vec::new();
    while sonic.act_frames == 0 && sonic.flow.mode == 4 && pre.len() < 400 {
        apply_bits(&mut sonic, 0);
        sonic.tick();
        pre.push(0);
        auto0.frame += 1;
    }
    if let Some((wx, wy)) = args.warp {
        apply_warp(&mut sonic, wx, wy);
    }
    let mut st = RollState {
        best_x: sonic.player.x_px(),
        sonic,
        auto: auto0,
        inputs: pre,
        deaths: 0,
        boss_min_hits: 99,
        ss_entered: false,
        ss_exited: false,
        emeralds: 0,
        rings_at_ss: 0,
        max_rings: 0,
        path: Vec::new(),
        wp_idx: 0,
        waypoints: waypoints.clone(),
    };
    let macros = plan_macros(args.plan_seg);
    let rollout = (args.plan_beam as u32) * 12; // --plan-beam = rollout/12
    let t0 = std::time::Instant::now();
    // Backtrack stack: (snapshot, tabu macro index, best score then)
    let mut stack: Vec<(RollState, usize, f64)> = Vec::new();
    let mut tabu: Vec<usize> = Vec::new();
    let mut decision: u64 = 0;
    let mut best_score_ever = f64::MIN;
    let mut stall: u32 = 0;
    loop {
        if plan_completed(&st.sonic, start_zone, start_act, args.giant_ring, st.ss_exited) {
            println!(
                "planner2: COMPLETED frames {} deaths {} best_x {} boss_min_hits {} ss_entered {} ss_exited {} rings_at_ss {} emeralds {:06b} max_rings {} mode {} zone {} act {} player ({},{}) rings {} lives {} wall_s {:.1}",
                st.inputs.len(), st.deaths, st.best_x, st.boss_min_hits,
                st.ss_entered as u8, st.ss_exited as u8, st.rings_at_ss,
                st.emeralds, st.max_rings, st.sonic.flow.mode,
                st.sonic.flow.zone, st.sonic.flow.act,
                st.sonic.player.x_px(), st.sonic.player.y_px(),
                st.sonic.player.rings, st.sonic.flow.lives,
                t0.elapsed().as_secs_f64()
            );
            if let Some(path) = &args.record {
                let _ = std::fs::write(path, format_rle(&st.inputs));
                println!("planner2: recorded {} frames to {path}", st.inputs.len());
            }
            return;
        }
        if st.inputs.len() as u64 >= args.plan_max
            || t0.elapsed().as_secs() > 240
            || st.sonic.flow.mode == 8 || st.sonic.flow.mode == 1
            || st.sonic.flow.mode == 3
            || (args.giant_ring && st.sonic.flow.mode == 6 && !st.ss_exited)
        {
            println!(
                "planner2: FAILED frames {} deaths {} best_x {} boss_min_hits {} ss {} mode {} zone {} act {} player ({},{}) rings {} lives {} wall_s {:.1}",
                st.inputs.len(), st.deaths, st.best_x, st.boss_min_hits,
                st.ss_entered as u8, st.sonic.flow.mode, st.sonic.flow.zone,
                st.sonic.flow.act, st.sonic.player.x_px(), st.sonic.player.y_px(),
                st.sonic.player.rings, st.sonic.flow.lives, t0.elapsed().as_secs_f64()
            );
            if let Some(path) = &args.record {
                let _ = std::fs::write(path, format_rle(&st.inputs));
                println!("planner2: recorded {} frames to {path}", st.inputs.len());
            }
            return;
        }
        // Evaluate macros by rollout.
        let mut results: Vec<(f64, usize)> = Vec::new();
        for (mi, &(kind, param, dir_bit)) in macros.iter().enumerate() {
            if tabu.contains(&mi) {
                continue;
            }
            let mut sim = RollState {
                sonic: st.sonic.clone(),
                auto: st.auto.clone(),
                inputs: st.inputs.clone(),
                deaths: st.deaths,
                best_x: st.best_x,
                boss_min_hits: st.boss_min_hits,
                ss_entered: st.ss_entered,
                ss_exited: st.ss_exited,
                emeralds: st.emeralds,
                rings_at_ss: st.rings_at_ss,
                max_rings: st.max_rings,
                path: st.path.clone(),
                wp_idx: st.wp_idx,
                waypoints: st.waypoints.clone(),
            };
            apply_macro(&mut sim, kind, param, dir_bit, args.plan_seg);
            // Rollout under autopilot, tracking best nav
            // distance reached along the way.
            let mut best_roll = f64::MIN;
            let mut rt = 0;
            while rt < rollout {
                apply_macro(&mut sim, 99, 0, 0, 12);
                let node = sim.node();
                let wi = sim.wp_idx.min(navs.len() - 1);
                let sc = plan_score(&node, goal, goal_kind, &lamps, args.plan_rings_weight, args.giant_ring, &navs[wi]);
                if sc > best_roll {
                    best_roll = sc;
                }
                if plan_completed(&sim.sonic, start_zone, start_act, args.giant_ring, sim.ss_exited) {
                    best_roll += 1.0e7;
                    break;
                }
                if sim.sonic.flow.mode == 8 || sim.sonic.flow.mode == 1 || sim.sonic.flow.mode == 3 {
                    best_roll -= 1.0e6;
                    break;
                }
                rt += 12;
            }
            let node = sim.node();
            let wi = sim.wp_idx.min(navs.len() - 1);
            let end_sc = plan_score(&node, goal, goal_kind, &lamps, args.plan_rings_weight, args.giant_ring, &navs[wi]);
            let mut sc = best_roll * 0.65 + end_sc * 0.35;
            if args.plan_seed != 0 {
                // Seeded restart diversity: deterministic
                // pseudo-noise per decision/macro.
                let mut h = args.plan_seed
                    .wrapping_mul(0x9E3779B97F4A7C15)
                    ^ (decision.wrapping_mul(0xBF58476D1CE4E5B9))
                    ^ ((mi as u64).wrapping_mul(0x94D049BB133111EB));
                h ^= h >> 29;
                h = h.wrapping_mul(0xBF58476D1CE4E5B9);
                h ^= h >> 32;
                sc += ((h % 2000) as f64 - 1000.0) * 1.5;
            }
            results.push((sc, mi));
        }
        results.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let (best_sc, best_mi) = results[0];
        // Stall / backtrack handling.
        if best_sc > best_score_ever + 50.0 {
            best_score_ever = best_sc;
            stall = 0;
        } else {
            stall += 1;
        }
        if decision % 8 == 0 {
            let snap = RollState {
                sonic: st.sonic.clone(),
                auto: st.auto.clone(),
                inputs: st.inputs.clone(),
                deaths: st.deaths,
                best_x: st.best_x,
                boss_min_hits: st.boss_min_hits,
                ss_entered: st.ss_entered,
                ss_exited: st.ss_exited,
                emeralds: st.emeralds,
                rings_at_ss: st.rings_at_ss,
                max_rings: st.max_rings,
                path: st.path.clone(),
                wp_idx: st.wp_idx,
                waypoints: st.waypoints.clone(),
            };
            stack.push((snap, best_mi, best_sc));
            if stack.len() > 90 {
                stack.remove(0);
            }
        }
        if stall > 28 && !stack.is_empty() {
            // Backtrack to the most recent snapshot and
            // tabu the macro that led here.
            let (snap, tabu_mi, _) = stack.pop().unwrap();
            println!(
                "planner2: backtrack at decision {} frames {} to frames {} tabu macro {} player ({},{})",
                decision, st.inputs.len(), snap.inputs.len(), tabu_mi,
                snap.sonic.player.x_px(), snap.sonic.player.y_px()
            );
            st = snap;
            tabu = vec![tabu_mi];
            stall = 0;
            best_score_ever = f64::MIN;
            decision += 1;
            continue;
        }
        tabu.clear();
        let (kind, param, dir_bit) = macros[best_mi];
        let deaths_before = st.deaths;
        apply_macro(&mut st, kind, param, dir_bit, args.plan_seg);
        decision += 1;
        if st.deaths > deaths_before && !stack.is_empty()
            && !plan_completed(&st.sonic, start_zone, start_act, args.giant_ring, st.ss_exited)
        {
            // Death is a dead end: backtrack at once
            // instead of respawning and re-walking.
            let (snap, tabu_mi, _) = stack.pop().unwrap();
            println!(
                "planner2: death backtrack at decision {} frames {} to frames {} tabu macro {}",
                decision, st.inputs.len(), snap.inputs.len(), tabu_mi
            );
            st = snap;
            tabu = vec![tabu_mi];
            stall = 0;
            best_score_ever = f64::MIN;
            continue;
        }
        if decision % 20 == 0 {
            println!(
                "planner2: decision {} frames {} player ({},{}) best_x {} deaths {} boss_min {} score {:.0} macro {} wall_s {:.1}",
                decision, st.inputs.len(), st.sonic.player.x_px(),
                st.sonic.player.y_px(), st.best_x, st.deaths,
                st.boss_min_hits, best_sc, best_mi, t0.elapsed().as_secs_f64()
            );
        }
    }
}


// Planner v3 (Task 2, dev harness only): best-first search
// over macro actions on cloned engine states. Differences
// from planner2's greedy rollout: a real frontier (priority
// = frames + weighted nav distance - progress bonuses),
// quantized visited-state dedup with per-key caps, cell
// novelty penalty, death-branch pruning, and stripped node
// storage (the ROM Vec is moved into a child for its macro
// and back out before storing, so clones never copy it;
// dev_fast clones already strip output-only state). Pad
// bits only, no cheats; records replay-verified full mode.

struct P3Node {
    parent: i32,
    // Macro index into p3_macros (root: -1) + frames it
    // ran. Inputs are reconstructed by re-applying the
    // macro chain from the root state, so the arena does
    // not allocate an input Vec per node.
    macro_idx: i16,
    seg_len: u16,
    // Boxed: Sonic/Autopilot are large inline structs and
    // the arena holds many expanded/pruned nodes.
    sonic: Option<Box<Sonic>>, // stripped (rom empty) in frontier
    auto: Option<Box<Autopilot>>,
    frames: u64,
    best_x: i32,
    boss_min_hits: i32,
    ss_entered: bool,
    ss_exited: bool,
    emeralds: u8,
    rings_at_ss: u16,
    max_rings: u16,
    wp_idx: usize,
    flags: u8, // bit0 airborne, bit1 rolling, bit2 on_object
    // Mutable level fields (planner4 shared-level search;
    // planner3 leaves defaults, its clones carry level).
    lvl_loop: Vec<bool>,
    lvl_bounds: [i32; 4],
    lvl_water: i32,
    lvl_has_water: bool,
    px: i32,
    py: i32,
    rings: u16,
    mode: u8,
    zone: u8,
    act: u8,
    lives: i16,
}

fn p3_macros(seg: u32) -> Vec<(u8, i32, u8)> {
    let half = (seg / 2) as i32;
    vec![
        (0, 0, 0),          // autopilot
        (1, 2, 0),          // autopilot, attempt+2
        (2, 0, B_R),        // hold right
        (2, 0, B_L),        // hold left
        (2, 0, 0),          // wait
        (3, 0, B_R),        // run right, jump now (hold 14)
        (3, half, B_R),     // run right, jump at half
        (3, 0, B_L),        // run left, jump now
        (4, 0, B_R),        // short hop right
        (9, half, B_R),     // full jump right at half
        (8, 0, B_R),        // roll right
        (8, 0, B_L),        // roll left
        (15, half, B_R),    // run up then roll
        (13, 0, B_R),       // bunny hop right
        (11, 0, B_R),       // right+up (look / fan / climb)
        (1, 1, 0),          // autopilot, attempt+1
        (1, 3, 0),          // autopilot, attempt+3
        (7, 16, 0),         // neutral jump
        (2, 0, B_D),        // down (crouch / slide / drop)
        (1, 5, 0),          // autopilot, attempt+5
        (3, 6, B_R),        // run right, jump at t=6
        (10, half, B_R),    // jump right, reverse mid-air
        (6, half + 6, B_R), // roll then jump
        (9, 0, B_L),        // full jump left now
        (3, half, B_L),     // run left, jump at half
        (4, 0, B_L),        // short hop left
    ]
}

pub fn run_planner3(args: &Args, mut sonic: Sonic) {
    let start_zone = sonic.flow.zone;
    let start_act = sonic.flow.act;
    let (goal, goal_kind, lamps) = plan_goal(&sonic, args.giant_ring);
    let mut waypoints: Vec<(i32, i32)> =
        if args.plan_no_wp { Vec::new() } else { lamps.clone() };
    for part in args.plan_wp.split(';') {
        let mut it = part.split(',');
        if let (Some(x), Some(y)) = (it.next(), it.next()) {
            if let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>()) {
                waypoints.push((x, y));
            }
        }
    }
    waypoints.sort();
    waypoints.dedup();
    // Drop waypoints behind spawn (SBZ3 spawns mid-level).
    let spawn_x = sonic.player.x_px();
    waypoints.retain(|w| w.0 > spawn_x - 256);
    let mut navs: Vec<NavField> = Vec::new();
    for wp in &waypoints {
        navs.push(NavField::build(&sonic, *wp));
    }
    navs.push(NavField::build(&sonic, goal));
    let nav = &navs[navs.len() - 1];
    println!(
        "planner3: zone {} act {} goal ({},{}) kind {} nav_start {:?} seg {} max {} wall {} frontier {} hweight {} fweight {} seed {} giant_ring {} waypoints {:?}",
        start_zone, start_act, goal.0, goal.1, goal_kind,
        nav.dist_at(sonic.player.x_px(), sonic.player.y_px()),
        args.plan_seg, args.plan_max, args.plan_wall,
        args.plan_frontier, args.plan_hweight, args.plan_fweight, args.plan_seed,
        args.giant_ring as u8, waypoints
    );
    sonic.dev_fast = true;
    let mut auto0 = Autopilot::new();
    auto0.giant_ring = args.giant_ring;
    let mut pre: Vec<u8> = Vec::new();
    while sonic.act_frames == 0 && sonic.flow.mode == 4 && pre.len() < 400 {
        apply_bits(&mut sonic, 0);
        sonic.tick();
        pre.push(0);
        auto0.frame += 1;
    }
    if let Some((wx, wy)) = args.warp {
        apply_warp(&mut sonic, wx, wy);
    }
    // The ROM Vec lives outside the search and is moved
    // into each child for its macro, then back out.
    let mut rom = std::mem::take(&mut sonic.rom);
    let root_template_sonic = sonic.clone();
    let root_template_auto = auto0.clone();
    let root = P3Node {
        parent: -1,
        macro_idx: -1,
        seg_len: pre.len() as u16,
        px: sonic.player.x_px(),
        py: sonic.player.y_px(),
        rings: sonic.player.rings,
        mode: sonic.flow.mode,
        zone: sonic.flow.zone,
        act: sonic.flow.act,
        lives: sonic.flow.lives,
        sonic: Some(Box::new(sonic)),
        auto: Some(Box::new(auto0)),
        frames: pre.len() as u64,
        best_x: spawn_x,
        boss_min_hits: 99,
        ss_entered: false,
        ss_exited: false,
        emeralds: 0,
        rings_at_ss: 0,
        max_rings: 0,
        wp_idx: 0,
        flags: 0,
        lvl_loop: Vec::new(),
        lvl_bounds: [0; 4],
        lvl_water: 0,
        lvl_has_water: false,
    };
    let macros = p3_macros(args.plan_seg);
    let t0 = std::time::Instant::now();
    let mut nodes: Vec<P3Node> = vec![root];
    // Frontier: (priority_milli, node_id), min-heap via Reverse.
    let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(i64, usize)>> =
        std::collections::BinaryHeap::new();
    heap.push(std::cmp::Reverse((0, 0)));
    // Visited: quantized key -> (best frames, count).
    let mut visited: std::collections::HashMap<(i32, i32, i32, u8, u8, i32, u8), (u64, u32)> =
        std::collections::HashMap::new();
    let mut cell_visits: std::collections::HashMap<(i32, i32), u32> =
        std::collections::HashMap::new();
    let mut expansions: u64 = 0;
    let mut generated: u64 = 0;
    let mut best_node: usize = 0;
    let mut best_priority: f64 = f64::MAX;
    let mut best_progress_node: usize = 0;
    let mut best_progress: f64 = f64::MIN;
    let mut max_best_x: i32 = 0;
    let mut completed_node: Option<usize> = None;

    let priority_of = |sonic: &Sonic,
                       frames: u64,
                       wp_idx: usize,
                       boss_min: i32,
                       ss_entered: bool,
                       ss_exited: bool,
                       emeralds: u8,
                       max_rings: u16,
                       cell_visits: &std::collections::HashMap<(i32, i32), u32>,
                       seed: u64,
                       mi: usize|
     -> f64 {
        let px = sonic.player.x_px();
        let py = sonic.player.y_px();
        let mut pr = frames as f64 * args.plan_fweight;
        if sonic.teleport.is_some() {
            pr -= 900.0;
        }
        if sonic.flow.mode == 5 {
            // Special stage: chase rings/emerald, exit.
            pr -= 30000.0;
            if let Some(ss) = &sonic.special {
                pr -= ss.rings() as f64 * 30.0;
                if ss.emerald_got() {
                    pr -= 50000.0;
                }
            }
            return pr;
        }
        if ss_exited {
            pr -= 60000.0;
            if emeralds != 0 {
                pr -= 40000.0;
            }
            return pr;
        }
        if ss_entered {
            pr -= 25000.0;
        }
        let wi = wp_idx.min(navs.len() - 1);
        let target = if wp_idx < waypoints.len() {
            waypoints[wp_idx]
        } else {
            goal
        };
        match navs[wi].dist_at(px, py) {
            Some(d) => pr += d as f64 * args.plan_hweight,
            None => {
                let gd = (((target.0 - px) as f64).powi(2)
                    + ((target.1 - py) as f64).powi(2))
                .sqrt();
                pr += 3500.0 + gd * 0.55;
            }
        }
        pr -= wp_idx as f64 * 1200.0;
        let lamps_passed = lamps.iter().filter(|l| px > l.0).count();
        pr -= lamps_passed as f64 * 150.0;
        if boss_min < 99 {
            pr -= (8 - boss_min).max(0) as f64 * 3000.0;
            if boss_min == 0 {
                pr -= 8000.0;
            }
        }
        if let Some(boss) = &sonic.boss {
            if boss.state >= 2 {
                pr -= 6000.0;
            }
        }
        let rings = sonic.player.rings as f64;
        if args.giant_ring {
            pr -= rings.min(64.0) * 110.0;
            pr -= (max_rings as f64).min(64.0) * 25.0;
        } else {
            pr -= rings.min(50.0) * args.plan_rings_weight * 2.5;
        }
        let spd = (sonic.player.gsp.abs().min(4096) as f64) / 256.0;
        pr -= spd * 16.0;
        // v70: SLZ girder ramps need carried speed; a
        // fast grounded state on a slope / a launched
        // airborne state is progress even when nav/euclid
        // momentarily worsen, else ramp lineages are
        // pruned at the layer wall.
        if !sonic.player.airborne && sonic.player.gsp.abs() > 1024 {
            pr -= (sonic.player.gsp.abs() - 1024) as f64 * 0.35;
            if sonic.player.angle != 0 {
                pr -= 350.0;
            }
        }
        if sonic.player.airborne && sonic.player.yvel < -1024 {
            pr -= (-sonic.player.yvel - 1024) as f64 * 0.25;
        }
        if sonic.player.airborne && sonic.player.yvel > 1024 {
            pr += (sonic.player.yvel - 1024) as f64 / 6.0;
        }
        if sonic.player.shield {
            pr -= 60.0;
        }
        // Riding a platform/block: preserve these states
        // (spoke/moving-block/elevator crossings are
        // timing waits the nav field cannot see).
        if sonic.player.on_object {
            pr -= 500.0;
        }
        if sonic.player.invincible_timer > 0 {
            pr -= 120.0;
        }
        let cell = (px.div_euclid(96), py.div_euclid(96));
        let cv = cell_visits.get(&cell).copied().unwrap_or(0);
        pr += (cv.min(40) as f64) * args.plan_novelty;
        if seed != 0 {
            let mut h = seed
                .wrapping_mul(0x9E3779B97F4A7C15)
                ^ ((px as i64 as u64).wrapping_mul(0xBF58476D1CE4E5B9))
                ^ ((py as i64 as u64).wrapping_mul(0x94D049BB133111EB))
                ^ ((mi as u64).wrapping_mul(0x2545F4914F6CDD1D));
            h ^= h >> 29;
            h = h.wrapping_mul(0xBF58476D1CE4E5B9);
            h ^= h >> 32;
            pr += ((h % 1600) as f64 - 800.0) * 0.9;
        }
        pr
    };

    while let Some(std::cmp::Reverse((_, nid))) = heap.pop() {
        if t0.elapsed().as_secs() > args.plan_wall {
            break;
        }
        // Take the node's state out (arena keeps inputs).
        let parent_sonic = match nodes[nid].sonic.take() {
            Some(s) => *s,
            None => continue,
        };
        let parent_auto = match nodes[nid].auto.take() {
            Some(a) => *a,
            None => continue,
        };
        let parent_frames = nodes[nid].frames;
        let parent_best_x = nodes[nid].best_x;
        let parent_boss_min = nodes[nid].boss_min_hits;
        let parent_ss_entered = nodes[nid].ss_entered;
        let parent_ss_exited = nodes[nid].ss_exited;
        let parent_emeralds = nodes[nid].emeralds;
        let parent_rings_at_ss = nodes[nid].rings_at_ss;
        let parent_max_rings = nodes[nid].max_rings;
        let parent_wp_idx = nodes[nid].wp_idx;
        expansions += 1;
        if expansions % 500 == 0 {
            let b = &nodes[best_node];
            println!(
                "planner3: expansions {} generated {} frontier {} best player ({},{}) best_x {} frames {} boss_min {} rings {} wall_s {:.1}",
                expansions, generated, heap.len(), b.px, b.py,
                b.best_x, b.frames, b.boss_min_hits, b.rings,
                t0.elapsed().as_secs_f64()
            );
        }
        for (mi, &(kind, param, dir_bit)) in macros.iter().enumerate() {
            let mut st = RollState {
                sonic: parent_sonic.clone(),
                auto: parent_auto.clone(),
                inputs: Vec::new(),
                deaths: 0,
                best_x: parent_best_x,
                boss_min_hits: parent_boss_min,
                ss_entered: parent_ss_entered,
                ss_exited: parent_ss_exited,
                emeralds: parent_emeralds,
                rings_at_ss: parent_rings_at_ss,
                max_rings: parent_max_rings,
                path: Vec::new(),
                wp_idx: parent_wp_idx,
                waypoints: waypoints.clone(),
            };
            st.sonic.rom = std::mem::take(&mut rom);
            // Apply macro frame by frame via 1-frame slices
            // so completion/death stops the segment exactly.
            // apply_macro with seg=1 re-derives jump timing
            // from t, so instead replicate its loop here by
            // calling it once for the whole segment and
            // accepting segment granularity, except that we
            // first check cheap preconditions. Segment
            // granularity is fine: completion is detected
            // at segment end and replay truncates there.
            apply_macro(&mut st, kind, param, dir_bit, args.plan_seg);
            rom = std::mem::take(&mut st.sonic.rom);
            generated += 1;
            let frames = parent_frames + st.inputs.len() as u64;
            if frames > args.plan_max {
                continue;
            }
            let done = plan_completed(
                &st.sonic, start_zone, start_act, args.giant_ring, st.ss_exited,
            );
            if st.deaths > 0 && !done {
                continue; // death branches pruned
            }
            let mode = st.sonic.flow.mode;
            if (mode == 8 || mode == 1 || mode == 3) && !done {
                continue;
            }
            if args.giant_ring && mode == 6 && !st.ss_exited {
                continue; // act ended without SS entry
            }
            // Falling far below the camera bottom bound is
            // a death pit; do not let nav distance chase it.
            if mode == 4 && st.sonic.player.airborne && st.sonic.player.yvel > 0 {
                if let Some(l) = &st.sonic.level {
                    if st.sonic.player.y_px() > l.boundary_bottom + 280 {
                        continue;
                    }
                }
            }
            // Quantized visited dedup.
            let px = st.sonic.player.x_px();
            let py = st.sonic.player.y_px();
            let rings_bucket: u8 = if args.giant_ring {
                (st.sonic.player.rings / 8).min(8) as u8
            } else if st.sonic.player.rings > 0 {
                1
            } else {
                0
            };
            let key = (
                px.div_euclid(20),
                py.div_euclid(20),
                (st.sonic.player.gsp / 512).clamp(-8, 8),
                (st.sonic.player.airborne as u8)
                    | ((st.sonic.player.rolling as u8) << 1)
                    | ((st.sonic.player.on_object as u8) << 2)
                    | ((st.sonic.player.underwater as u8) << 3),
                st.wp_idx.min(15) as u8,
                st.boss_min_hits,
                rings_bucket,
            );
            if !done {
                let entry = visited.entry(key).or_insert((u64::MAX, 0));
                if entry.1 >= args.plan_visit_cap && entry.0 + 48 <= frames {
                    continue;
                }
                if frames < entry.0 {
                    entry.0 = frames;
                }
                entry.1 += 1;
            }
            let pr = priority_of(
                &st.sonic, frames, st.wp_idx, st.boss_min_hits,
                st.ss_entered, st.ss_exited, st.emeralds,
                st.max_rings, &cell_visits, args.plan_seed, mi,
            );
            let cell = (px.div_euclid(96), py.div_euclid(96));
            *cell_visits.entry(cell).or_insert(0) += 1;
            let child_flags = (st.sonic.player.airborne as u8)
                | ((st.sonic.player.rolling as u8) << 1)
                | ((st.sonic.player.on_object as u8) << 2);
            let node = P3Node {
                parent: nid as i32,
                macro_idx: mi as i16,
                seg_len: st.inputs.len() as u16,
                px,
                py,
                rings: st.sonic.player.rings,
                mode,
                zone: st.sonic.flow.zone,
                act: st.sonic.flow.act,
                lives: st.sonic.flow.lives,
                sonic: Some(Box::new(st.sonic)),
                auto: Some(Box::new(st.auto)),
                frames,
                best_x: st.best_x,
                boss_min_hits: st.boss_min_hits,
                ss_entered: st.ss_entered,
                ss_exited: st.ss_exited,
                emeralds: st.emeralds,
                rings_at_ss: st.rings_at_ss,
                max_rings: st.max_rings,
                wp_idx: st.wp_idx,
                flags: child_flags,
                lvl_loop: Vec::new(),
                lvl_bounds: [0; 4],
                lvl_water: 0,
                lvl_has_water: false,
            };
            nodes.push(node);
            let cid = nodes.len() - 1;
            if pr < best_priority {
                best_priority = pr;
                best_node = cid;
            }
            if nodes[cid].best_x > max_best_x {
                max_best_x = nodes[cid].best_x;
            }
            let progress = nodes[cid].wp_idx as f64 * 20000.0
                + nodes[cid].best_x as f64
                + if nodes[cid].boss_min_hits < 99 {
                    (8 - nodes[cid].boss_min_hits).max(0) as f64 * 4000.0
                } else { 0.0 }
                + if nodes[cid].ss_entered { 30000.0 } else { 0.0 }
                - frames as f64 * 0.02;
            if progress > best_progress {
                best_progress = progress;
                best_progress_node = cid;
            }
            if done {
                completed_node = Some(cid);
                break;
            }
            heap.push(std::cmp::Reverse(((pr * 1000.0) as i64, cid)));
        }
        // Parent state no longer needed.
        drop(parent_sonic);
        if completed_node.is_some() {
            break;
        }
        // Bound visited memory: resetting allows some
        // re-exploration but keeps the search alive.
        if visited.len() > 500000 {
            visited.clear();
        }
        // Frontier cap: rebuild keeping the best half.
        if heap.len() > args.plan_frontier {
            let mut items: Vec<(i64, usize)> =
                heap.drain().map(|r| r.0).collect();
            items.sort();
            let keep = (args.plan_frontier * 3 / 4).max(256);
            for (i, (p, id)) in items.into_iter().enumerate() {
                if i < keep {
                    heap.push(std::cmp::Reverse((p, id)));
                } else {
                    // Free pruned frontier state; the arena
                    // keeps only its inputs for reconstruction.
                    nodes[id].sonic = None;
                    nodes[id].auto = None;
                }
            }
        }
    }

    let (final_id, completed) = match completed_node {
        Some(id) => (id, true),
        None => (best_progress_node, false),
    };
    // Reconstruct inputs root -> final.
    let mut chain: Vec<usize> = Vec::new();
    let mut cur = final_id as i32;
    while cur >= 0 {
        chain.push(cur as usize);
        cur = nodes[cur as usize].parent;
    }
    chain.reverse();
    let mut inputs: Vec<u8> = pre.clone();
    {
        // Re-apply the macro chain from the root state to
        // recover the exact pad-bit record.
        let mut st = RollState {
            sonic: root_template_sonic,
            auto: root_template_auto,
            inputs: Vec::new(),
            deaths: 0,
            best_x: spawn_x,
            boss_min_hits: 99,
            ss_entered: false,
            ss_exited: false,
            emeralds: 0,
            rings_at_ss: 0,
            max_rings: 0,
            path: Vec::new(),
            wp_idx: 0,
            waypoints: waypoints.clone(),
        };
        st.sonic.rom = std::mem::take(&mut rom);
        for id in chain.iter().skip(1) {
            let node = &nodes[*id];
            let (kind, param, dir_bit) = macros[node.macro_idx as usize];
            st.inputs.clear();
            apply_macro(&mut st, kind, param, dir_bit, node.seg_len as u32);
            inputs.extend_from_slice(&st.inputs);
        }
        let fnode = &nodes[final_id];
        if st.sonic.player.x_px() != fnode.px || st.sonic.player.y_px() != fnode.py {
            println!(
                "planner3: WARNING reconstruction end ({},{}) != node ({},{})",
                st.sonic.player.x_px(), st.sonic.player.y_px(), fnode.px, fnode.py
            );
        }
    }
    let f = &nodes[final_id];
    println!(
        "planner3: {} frames {} deaths 0 best_x {} boss_min_hits {} ss_entered {} ss_exited {} rings_at_ss {} emeralds {:06b} max_rings {} mode {} zone {} act {} player ({},{}) rings {} lives {} expansions {} generated {} wall_s {:.1}",
        if completed { "COMPLETED" } else { "FAILED" },
        inputs.len(), f.best_x, f.boss_min_hits,
        f.ss_entered as u8, f.ss_exited as u8, f.rings_at_ss,
        f.emeralds, f.max_rings, f.mode, f.zone, f.act,
        f.px, f.py, f.rings, f.lives,
        expansions, generated, t0.elapsed().as_secs_f64()
    );
    if let Some(path) = &args.record {
        let _ = std::fs::write(path, format_rle(&inputs));
        println!("planner3: recorded {} frames to {path}", inputs.len());
    }
}


// Planner v4 (Task 2, dev harness only): beam generations
// over the same macros/scoring as planner3. Best-first
// (planner3) exhausts its frontier at platform/spring
// obstacles where waiting or revisiting a quantized state
// at a later phase is required; beam generations keep a
// diverse population by depth and never exhaust. Selection
// mixes priority, best_x, boss/ring progress and cell
// novelty with per-key/per-cell caps. Pad bits only;
// records replay-verified in full mode.

pub fn run_planner4(args: &Args, mut sonic: Sonic) {
    let start_zone = sonic.flow.zone;
    let start_act = sonic.flow.act;
    let (goal, goal_kind, lamps) = plan_goal(&sonic, args.giant_ring);
    let mut waypoints: Vec<(i32, i32)> =
        if args.plan_no_wp { Vec::new() } else { lamps.clone() };
    for part in args.plan_wp.split(';') {
        let mut it = part.split(',');
        if let (Some(x), Some(y)) = (it.next(), it.next()) {
            if let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>()) {
                waypoints.push((x, y));
            }
        }
    }
    waypoints.sort();
    waypoints.dedup();
    let spawn_x = sonic.player.x_px();
    waypoints.retain(|w| w.0 > spawn_x - 256);
    let mut navs: Vec<NavField> = Vec::new();
    for wp in &waypoints {
        navs.push(NavField::build(&sonic, *wp));
    }
    navs.push(NavField::build(&sonic, goal));
    let nav = &navs[navs.len() - 1];
    let beam_cap = if args.plan_beam > 0 { args.plan_beam } else { 96 };
    println!(
        "planner4: zone {} act {} goal ({},{}) kind {} nav_start {:?} beam {} seg {} max {} wall {} hweight {} fweight {} seed {} giant_ring {} waypoints {:?}",
        start_zone, start_act, goal.0, goal.1, goal_kind,
        nav.dist_at(sonic.player.x_px(), sonic.player.y_px()),
        beam_cap, args.plan_seg, args.plan_max, args.plan_wall,
        args.plan_hweight, args.plan_fweight, args.plan_seed,
        args.giant_ring as u8, waypoints
    );
    sonic.dev_fast = true;
    let mut auto0 = Autopilot::new();
    auto0.giant_ring = args.giant_ring;
    let mut pre: Vec<u8> = Vec::new();
    while sonic.act_frames == 0 && sonic.flow.mode == 4 && pre.len() < 400 {
        apply_bits(&mut sonic, 0);
        sonic.tick();
        pre.push(0);
        auto0.frame += 1;
    }
    if let Some((wx, wy)) = args.warp {
        apply_warp(&mut sonic, wx, wy);
    }
    // Optional in-act prefix record: replay it (past the
    // pre-roll already applied) so the beam starts with
    // full diversity at a known stall point. The prefix
    // is itself pad bits played in-act; the emitted
    // record is prefix + searched suffix.
    let mut prefix_inputs: Vec<u8> = Vec::new();
    let mut root_best_x = spawn_x;
    let mut root_max_rings: u16 = 0;
    if !args.plan_prefix.is_empty() {
        let text = std::fs::read_to_string(&args.plan_prefix)
            .unwrap_or_default();
        prefix_inputs = parse_rle(&text);
        for bits in prefix_inputs.iter().skip(pre.len()) {
            apply_bits(&mut sonic, *bits);
            sonic.tick();
            auto0.frame += 1;
            root_best_x = root_best_x.max(sonic.player.x_px());
            root_max_rings = root_max_rings.max(sonic.player.rings);
        }
        println!(
            "planner4: prefix {} frames -> player ({},{}) best_x {} rings {}",
            prefix_inputs.len(), sonic.player.x_px(),
            sonic.player.y_px(), root_best_x, sonic.player.rings
        );
    }
    let mut rom = std::mem::take(&mut sonic.rom);
    // Shared-level search (v7): clones strip `level`
    // (blocks/chunks/collision/layout are immutable and
    // ~50KB); one template level is moved into each
    // child for its macro and back out, with the mutable
    // level fields (loop swaps, boundaries, water) saved
    // per node. Evolution is identical; records are
    // still replay-verified full mode.
    sonic.dev_strip_level = true;
    let mut shared_level = sonic.level.take();
    let pristine_level = shared_level.clone();
    let (root_lvl_loop, root_lvl_bounds, root_lvl_water, root_lvl_has_water) =
        match &shared_level {
            Some(l) => (
                l.loop_swapped.clone(),
                [l.boundary_left, l.boundary_right, l.boundary_top, l.boundary_bottom],
                l.water_level,
                l.has_water,
            ),
            None => (Vec::new(), [0; 4], 0, false),
        };
    let root_wp_idx = waypoints
        .iter()
        .filter(|w| w.0 < sonic.player.x_px() - 112)
        .count();
    let root_template_sonic = sonic.clone();
    let root_template_auto = auto0.clone();
    let root = P3Node {
        parent: -1,
        macro_idx: -1,
        seg_len: pre.len() as u16,
        px: sonic.player.x_px(),
        py: sonic.player.y_px(),
        rings: sonic.player.rings,
        mode: sonic.flow.mode,
        zone: sonic.flow.zone,
        act: sonic.flow.act,
        lives: sonic.flow.lives,
        sonic: Some(Box::new(sonic)),
        auto: Some(Box::new(auto0)),
        frames: if prefix_inputs.is_empty() {
            pre.len() as u64
        } else {
            prefix_inputs.len() as u64
        },
        best_x: root_best_x,
        boss_min_hits: 99,
        ss_entered: false,
        ss_exited: false,
        emeralds: 0,
        rings_at_ss: 0,
        max_rings: root_max_rings,
        // Prefix seeding (v7): skip waypoints already
        // passed by the prefix, else the beam targets a
        // point behind it forever.
        wp_idx: root_wp_idx,
        flags: 0,
        lvl_loop: root_lvl_loop,
        lvl_bounds: root_lvl_bounds,
        lvl_water: root_lvl_water,
        lvl_has_water: root_lvl_has_water,
    };
    let macros = p3_macros(args.plan_seg);
    let t0 = std::time::Instant::now();
    let mut nodes: Vec<P3Node> = vec![root];
    let mut beam: Vec<usize> = vec![0];
    let mut cell_visits: std::collections::HashMap<(i32, i32), u32> =
        std::collections::HashMap::new();
    let mut expansions: u64 = 0;
    let mut generated: u64 = 0;
    let mut generation: u64 = 0;
    let mut best_progress_node: usize = 0;
    let mut best_progress: f64 = f64::MIN;
    let mut completed_node: Option<usize> = None;

    // Priority (lower better), same shape as planner3.
    let priority_of = |sonic: &Sonic,
                       frames: u64,
                       wp_idx: usize,
                       boss_min: i32,
                       ss_entered: bool,
                       ss_exited: bool,
                       emeralds: u8,
                       max_rings: u16,
                       cell_visits: &std::collections::HashMap<(i32, i32), u32>,
                       seed: u64,
                       mi: usize|
     -> f64 {
        let px = sonic.player.x_px();
        let py = sonic.player.y_px();
        let mut pr = frames as f64 * args.plan_fweight;
        if sonic.flow.mode == 5 {
            pr -= 30000.0;
            if let Some(ss) = &sonic.special {
                pr -= ss.rings() as f64 * 30.0;
                if ss.emerald_got() {
                    pr -= 50000.0;
                }
            }
            return pr;
        }
        if ss_exited {
            pr -= 60000.0;
            if emeralds != 0 {
                pr -= 40000.0;
            }
            return pr;
        }
        if ss_entered {
            pr -= 25000.0;
        }
        let wi = wp_idx.min(navs.len() - 1);
        let target = if wp_idx < waypoints.len() {
            waypoints[wp_idx]
        } else {
            goal
        };
        match navs[wi].dist_at(px, py) {
            Some(d) => pr += d as f64 * args.plan_hweight,
            None => {
                let gd = (((target.0 - px) as f64).powi(2)
                    + ((target.1 - py) as f64).powi(2))
                .sqrt();
                pr += 3500.0 + gd * 0.55;
            }
        }
        pr -= wp_idx as f64 * 1200.0;
        let lamps_passed = lamps.iter().filter(|l| px > l.0).count();
        pr -= lamps_passed as f64 * 150.0;
        if boss_min < 99 {
            pr -= (8 - boss_min).max(0) as f64 * 3000.0;
            if boss_min == 0 {
                pr -= 8000.0;
            }
        }
        if let Some(boss) = &sonic.boss {
            if boss.state >= 2 {
                pr -= 6000.0;
            } else if boss.state == 1 {
                // Fight in progress (v7): stay near the
                // machine and do not run past the capsule
                // (MZ3 beam fell past x6656, boss untouched).
                pr -= 6000.0;
                let bd = (((boss.x >> 8) - px) as f64).abs()
                    + (((boss.y >> 8) - py) as f64).abs();
                pr += bd * 4.0;
                if px > goal.0 + 64 {
                    pr += (px - goal.0) as f64 * 20.0;
                }
            }
        }
        // Riding a platform/block (v7, as planner3):
        // timing-wait states the nav field cannot see.
        if sonic.player.on_object {
            pr -= 500.0;
        }
        // Fell past/below the goal (SLZ1/SBZ1/MZ3 beams
        // ended below the signpost): heavily penalise.
        if px > goal.0 - 160 && py > goal.1 + 320 {
            pr += 8000.0 + (py - goal.1) as f64 * 4.0;
        }
        let rings = sonic.player.rings as f64;
        if args.giant_ring {
            pr -= rings.min(64.0) * 110.0;
            pr -= (max_rings as f64).min(64.0) * 25.0;
        } else {
            pr -= rings.min(50.0) * args.plan_rings_weight * 2.5;
        }
        let spd = (sonic.player.gsp.abs().min(4096) as f64) / 256.0;
        pr -= spd * 16.0;
        // v70: SLZ girder ramps need carried speed; a
        // fast grounded state on a slope / a launched
        // airborne state is progress even when nav/euclid
        // momentarily worsen, else ramp lineages are
        // pruned at the layer wall.
        if !sonic.player.airborne && sonic.player.gsp.abs() > 1024 {
            pr -= (sonic.player.gsp.abs() - 1024) as f64 * 0.35;
            if sonic.player.angle != 0 {
                pr -= 350.0;
            }
        }
        if sonic.player.airborne && sonic.player.yvel < -1024 {
            pr -= (-sonic.player.yvel - 1024) as f64 * 0.25;
        }
        if sonic.player.airborne && sonic.player.yvel > 1024 {
            pr += (sonic.player.yvel - 1024) as f64 / 6.0;
        }
        if sonic.player.shield {
            pr -= 60.0;
        }
        if sonic.player.invincible_timer > 0 {
            pr -= 120.0;
        }
        let cell = (px.div_euclid(96), py.div_euclid(96));
        let cv = cell_visits.get(&cell).copied().unwrap_or(0);
        pr += (cv.min(60) as f64) * args.plan_novelty;
        if seed != 0 {
            let mut h = seed
                .wrapping_mul(0x9E3779B97F4A7C15)
                ^ ((px as i64 as u64).wrapping_mul(0xBF58476D1CE4E5B9))
                ^ ((py as i64 as u64).wrapping_mul(0x94D049BB133111EB))
                ^ ((mi as u64).wrapping_mul(0x2545F4914F6CDD1D));
            h ^= h >> 29;
            h = h.wrapping_mul(0xBF58476D1CE4E5B9);
            h ^= h >> 32;
            pr += ((h % 1600) as f64 - 800.0) * 0.9;
        }
        pr
    };

    while completed_node.is_none()
        && t0.elapsed().as_secs() <= args.plan_wall
        && !beam.is_empty()
    {
        generation += 1;
        // Candidate pool: (priority, node_id).
        let mut pool: Vec<(f64, usize)> = Vec::new();
        let cur_beam = std::mem::take(&mut beam);
        for &nid in &cur_beam {
            if nodes[nid].frames > args.plan_max {
                nodes[nid].sonic = None;
                nodes[nid].auto = None;
                continue;
            }
            let parent_sonic = match nodes[nid].sonic.take() {
                Some(s) => *s,
                None => continue,
            };
            let parent_auto = match nodes[nid].auto.take() {
                Some(a) => *a,
                None => continue,
            };
            let parent_frames = nodes[nid].frames;
            expansions += 1;
            for (mi, &(kind, param, dir_bit)) in macros.iter().enumerate() {
                let mut st = RollState {
                    sonic: parent_sonic.clone(),
                    auto: parent_auto.clone(),
                    inputs: Vec::new(),
                    deaths: 0,
                    best_x: nodes[nid].best_x,
                    boss_min_hits: nodes[nid].boss_min_hits,
                    ss_entered: nodes[nid].ss_entered,
                    ss_exited: nodes[nid].ss_exited,
                    emeralds: nodes[nid].emeralds,
                    rings_at_ss: nodes[nid].rings_at_ss,
                    max_rings: nodes[nid].max_rings,
                    path: Vec::new(),
                    wp_idx: nodes[nid].wp_idx,
                    waypoints: waypoints.clone(),
                };
                st.sonic.rom = std::mem::take(&mut rom);
                if let Some(l) = &mut shared_level {
                    l.loop_swapped = nodes[nid].lvl_loop.clone();
                    l.boundary_left = nodes[nid].lvl_bounds[0];
                    l.boundary_right = nodes[nid].lvl_bounds[1];
                    l.boundary_top = nodes[nid].lvl_bounds[2];
                    l.boundary_bottom = nodes[nid].lvl_bounds[3];
                    l.water_level = nodes[nid].lvl_water;
                    l.has_water = nodes[nid].lvl_has_water;
                }
                st.sonic.level = shared_level.take();
                apply_macro(&mut st, kind, param, dir_bit, args.plan_seg);
                rom = std::mem::take(&mut st.sonic.rom);
                // Extract level: same act (or SS) keeps the
                // shared level + mutable fields; a foreign
                // level (act transition) restores pristine.
                let same_act = st.sonic.flow.zone == start_zone
                    && st.sonic.flow.act == start_act;
                let (child_lvl_loop, child_lvl_bounds, child_lvl_water, child_lvl_has_water) =
                    if same_act {
                        match st.sonic.level.take() {
                            Some(l) => {
                                let f = (
                                    l.loop_swapped.clone(),
                                    [l.boundary_left, l.boundary_right, l.boundary_top, l.boundary_bottom],
                                    l.water_level,
                                    l.has_water,
                                );
                                shared_level = Some(l);
                                f
                            }
                            None => {
                                shared_level = pristine_level.clone();
                                (nodes[nid].lvl_loop.clone(), nodes[nid].lvl_bounds, nodes[nid].lvl_water, nodes[nid].lvl_has_water)
                            }
                        }
                    } else {
                        st.sonic.level = None;
                        shared_level = pristine_level.clone();
                        (nodes[nid].lvl_loop.clone(), nodes[nid].lvl_bounds, nodes[nid].lvl_water, nodes[nid].lvl_has_water)
                    };
                generated += 1;
                let frames = parent_frames + st.inputs.len() as u64;
                if frames > args.plan_max {
                    continue;
                }
                let mut done = plan_completed(
                    &st.sonic, start_zone, start_act, args.giant_ring, st.ss_exited,
                );
                if let Some((tx, ty, tr)) = args.plan_target {
                    if st.deaths == 0
                        && st.sonic.flow.mode == 4
                        && (st.sonic.player.x_px() - tx).abs() <= tr
                        && (st.sonic.player.y_px() - ty).abs() <= tr
                        && (!st.sonic.player.airborne
                            || st.sonic.player.on_object)
                    {
                        done = true;
                    }
                }
                if st.deaths > 0 && !done {
                    continue;
                }
                let mode = st.sonic.flow.mode;
                if (mode == 8 || mode == 1 || mode == 3) && !done {
                    continue;
                }
                if args.giant_ring && mode == 6 && !st.ss_exited {
                    continue;
                }
                if args.plan_require_emerald && st.ss_exited && st.emeralds == 0 {
                    continue; // exited SS without the emerald
                }
                if mode == 4 && st.sonic.player.airborne && st.sonic.player.yvel > 0
                    && st.sonic.player.y_px() > child_lvl_bounds[3] + 280
                {
                    continue;
                }
                let px = st.sonic.player.x_px();
                let py = st.sonic.player.y_px();
                let pr = priority_of(
                    &st.sonic, frames, st.wp_idx, st.boss_min_hits,
                    st.ss_entered, st.ss_exited, st.emeralds,
                    st.max_rings, &cell_visits, args.plan_seed, mi,
                );
                let cell = (px.div_euclid(96), py.div_euclid(96));
                *cell_visits.entry(cell).or_insert(0) += 1;
                let child_flags = (st.sonic.player.airborne as u8)
                    | ((st.sonic.player.rolling as u8) << 1)
                    | ((st.sonic.player.on_object as u8) << 2)
                    | ((st.sonic.teleport.is_some() as u8) << 3);
                let node = P3Node {
                    parent: nid as i32,
                    macro_idx: mi as i16,
                    seg_len: st.inputs.len() as u16,
                    px,
                    py,
                    rings: st.sonic.player.rings,
                    mode,
                    zone: st.sonic.flow.zone,
                    act: st.sonic.flow.act,
                    lives: st.sonic.flow.lives,
                    sonic: Some(Box::new(st.sonic)),
                    auto: Some(Box::new(st.auto)),
                    frames,
                    best_x: st.best_x,
                    boss_min_hits: st.boss_min_hits,
                    ss_entered: st.ss_entered,
                    ss_exited: st.ss_exited,
                    emeralds: st.emeralds,
                    rings_at_ss: st.rings_at_ss,
                    max_rings: st.max_rings,
                    wp_idx: st.wp_idx,
                    flags: child_flags,
                    lvl_loop: child_lvl_loop,
                    lvl_bounds: child_lvl_bounds,
                    lvl_water: child_lvl_water,
                    lvl_has_water: child_lvl_has_water,
                };
                nodes.push(node);
                let cid = nodes.len() - 1;
                let progress = nodes[cid].wp_idx as f64 * 20000.0
                    + nodes[cid].best_x as f64
                    + if nodes[cid].boss_min_hits < 99 {
                        (8 - nodes[cid].boss_min_hits).max(0) as f64 * 4000.0
                    } else { 0.0 }
                    + if nodes[cid].ss_entered { 30000.0 } else { 0.0 }
                    - frames as f64 * 0.02;
                if progress > best_progress {
                    best_progress = progress;
                    best_progress_node = cid;
                }
                if done {
                    completed_node = Some(cid);
                    break;
                }
                pool.push((pr, cid));
            }
            drop(parent_sonic);
            drop(parent_auto);
            if completed_node.is_some() {
                break;
            }
            // Bound pool memory between parents.
            if pool.len() > 5200 {
                pool.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                for &(_, id) in pool.iter().skip(2600) {
                    nodes[id].sonic = None;
                    nodes[id].auto = None;
                }
                pool.truncate(2600);
            }
        }
        if completed_node.is_some() {
            break;
        }
        if pool.is_empty() {
            break;
        }
        // Selection: priority with diversity caps, then
        // best_x / novelty reserves.
        pool.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut next_beam: Vec<usize> = Vec::new();
        let mut in_beam: std::collections::HashSet<usize> =
            std::collections::HashSet::new();
        let mut key_counts: std::collections::HashMap<(i32, i32, u8, u8), u32> =
            std::collections::HashMap::new();
        let mut cell_counts: std::collections::HashMap<(i32, i32), u32> =
            std::collections::HashMap::new();
        let main_quota = (beam_cap * 6 / 10).max(1);
        for &(_, id) in &pool {
            if next_beam.len() >= main_quota {
                break;
            }
            let n = &nodes[id];
            let key = (n.px.div_euclid(20), n.py.div_euclid(20), n.wp_idx.min(15) as u8, n.flags);
            let cell = (n.px.div_euclid(96), n.py.div_euclid(96));
            if key_counts.get(&key).copied().unwrap_or(0) >= 2 {
                continue;
            }
            if cell_counts.get(&cell).copied().unwrap_or(0) >= 10 {
                continue;
            }
            *key_counts.entry(key).or_insert(0) += 1;
            *cell_counts.entry(cell).or_insert(0) += 1;
            next_beam.push(id);
            in_beam.insert(id);
        }
        // Reserve: grounded states (beam must not converge
        // to all-falling lineages at a pit/platform edge).
        for &(_, id) in &pool {
            if next_beam.len() >= beam_cap * 3 / 4 {
                break;
            }
            if nodes[id].flags & 1 == 0 && in_beam.insert(id) {
                next_beam.push(id);
            }
        }
        // Reserve: riding a platform/block (timing waits).
        for &(_, id) in &pool {
            if next_beam.len() >= beam_cap * 17 / 20 {
                break;
            }
            if nodes[id].flags & 4 != 0 && in_beam.insert(id) {
                next_beam.push(id);
            }
        }
        // Reserve: furthest progress.
        let mut by_x: Vec<usize> = pool.iter().map(|p| p.1).collect();
        by_x.sort_by_key(|&id| {
            std::cmp::Reverse(
                nodes[id].wp_idx as i64 * 20000 + nodes[id].best_x as i64
                    + if nodes[id].boss_min_hits < 99 {
                        (8 - nodes[id].boss_min_hits).max(0) as i64 * 4000
                    } else { 0 },
            )
        });
        for id in by_x {
            if next_beam.len() >= beam_cap * 9 / 10 {
                break;
            }
            if in_beam.insert(id) {
                next_beam.push(id);
            }
        }
        // Reserve: novelty (least-visited cells), priority order.
        let mut by_novel: Vec<(u32, usize)> = pool
            .iter()
            .map(|&(_, id)| {
                let cell = (nodes[id].px.div_euclid(96), nodes[id].py.div_euclid(96));
                (cell_visits.get(&cell).copied().unwrap_or(0), id)
            })
            .collect();
        by_novel.sort();
        for (_, id) in by_novel {
            if next_beam.len() >= beam_cap {
                break;
            }
            if in_beam.insert(id) {
                next_beam.push(id);
            }
        }
        // Fill any remainder by priority.
        for &(_, id) in &pool {
            if next_beam.len() >= beam_cap {
                break;
            }
            if in_beam.insert(id) {
                next_beam.push(id);
            }
        }
        // Free non-selected pool states.
        for &(_, id) in &pool {
            if !in_beam.contains(&id) {
                nodes[id].sonic = None;
                nodes[id].auto = None;
            }
        }
        beam = next_beam;
        if generation % 20 == 0 {
            let b = &nodes[best_progress_node];
            println!(
                "planner4: gen {} beam {} expansions {} generated {} best player ({},{}) best_x {} frames {} boss_min {} rings {} wall_s {:.1}",
                generation, beam.len(), expansions, generated, b.px, b.py,
                b.best_x, b.frames, b.boss_min_hits, b.rings,
                t0.elapsed().as_secs_f64()
            );
        }
    }

    let (final_id, completed) = match completed_node {
        Some(id) => (id, true),
        None => (best_progress_node, false),
    };
    let mut chain: Vec<usize> = Vec::new();
    let mut cur = final_id as i32;
    while cur >= 0 {
        chain.push(cur as usize);
        cur = nodes[cur as usize].parent;
    }
    chain.reverse();
    let mut inputs: Vec<u8> = if prefix_inputs.is_empty() {
        pre.clone()
    } else {
        prefix_inputs.clone()
    };
    {
        let mut st = RollState {
            sonic: root_template_sonic,
            auto: root_template_auto,
            inputs: Vec::new(),
            deaths: 0,
            best_x: spawn_x,
            boss_min_hits: 99,
            ss_entered: false,
            ss_exited: false,
            emeralds: 0,
            rings_at_ss: 0,
            max_rings: 0,
            path: Vec::new(),
            wp_idx: 0,
            waypoints: waypoints.clone(),
        };
        st.sonic.rom = std::mem::take(&mut rom);
        st.sonic.level = shared_level.take().or_else(|| pristine_level.clone());
        if let Some(l) = &mut st.sonic.level {
            l.loop_swapped = nodes[0].lvl_loop.clone();
            l.boundary_left = nodes[0].lvl_bounds[0];
            l.boundary_right = nodes[0].lvl_bounds[1];
            l.boundary_top = nodes[0].lvl_bounds[2];
            l.boundary_bottom = nodes[0].lvl_bounds[3];
            l.water_level = nodes[0].lvl_water;
            l.has_water = nodes[0].lvl_has_water;
        }
        for id in chain.iter().skip(1) {
            let node = &nodes[*id];
            let (kind, param, dir_bit) = macros[node.macro_idx as usize];
            st.inputs.clear();
            apply_macro(&mut st, kind, param, dir_bit, node.seg_len as u32);
            inputs.extend_from_slice(&st.inputs);
        }
        let fnode = &nodes[final_id];
        if st.sonic.player.x_px() != fnode.px || st.sonic.player.y_px() != fnode.py {
            println!(
                "planner4: WARNING reconstruction end ({},{}) != node ({},{})",
                st.sonic.player.x_px(), st.sonic.player.y_px(), fnode.px, fnode.py
            );
        }
    }
    let f = &nodes[final_id];
    println!(
        "planner4: {} frames {} deaths 0 best_x {} boss_min_hits {} ss_entered {} ss_exited {} rings_at_ss {} emeralds {:06b} max_rings {} mode {} zone {} act {} player ({},{}) rings {} lives {} expansions {} generated {} wall_s {:.1}",
        if completed { "COMPLETED" } else { "FAILED" },
        inputs.len(), f.best_x, f.boss_min_hits,
        f.ss_entered as u8, f.ss_exited as u8, f.rings_at_ss,
        f.emeralds, f.max_rings, f.mode, f.zone, f.act,
        f.px, f.py, f.rings, f.lives,
        expansions, generated, t0.elapsed().as_secs_f64()
    );
    if let Some(path) = &args.record {
        let _ = std::fs::write(path, format_rle(&inputs));
        println!("planner4: recorded {} frames to {path}", inputs.len());
    }
}


// Planner v5 (phase-v8, dev harness only): persistent
// best-first frontier on planner4's shared-level clones.
// Planner4's generational beam forces every lineage to the
// same depth: once a gate (seesaw timing, climb junction)
// stalls progress, the beam must keep moving, novelty
// disperses it, and the gate lineage is lost (v7 logs:
// best_x reached by gen ~60-120, then ~350s of wandering).
// V5 keeps a persistent frontier (backtracking to earlier
// gate states), expands the best batch each round with a
// per-cell cap, prunes the frontier with route-band /
// grounded / on-object / furthest / novelty reserves,
// uses fine-timing macros (jump/wait offsets every 2-3f,
// jump-on-landing), a visited-state cap keyed with
// velocity + time phase (moving-object timing variants
// survive), small seed noise, and stagnation restarts
// from an elite archive with a bumped seed and decayed
// visit counts. Pad bits only; records replay-verified
// in full mode before any completion claim.

fn p5_macros(seg: u32) -> Vec<(u8, i32, u8)> {
    let s = seg as i32;
    let mut v: Vec<(u8, i32, u8)> = vec![
        (0, 0, 0),       // autopilot
        (1, 1, 0),       // autopilot attempt+1
        (1, 2, 0),
        (1, 3, 0),
        (1, 5, 0),
        (2, 0, B_R),     // hold right
        (2, 0, B_L),     // hold left
        (2, 0, 0),       // wait
        (2, 0, B_D),     // down
        (8, 0, B_R),     // roll right
        (8, 0, B_L),     // roll left
        (13, 0, B_R),    // bunny hop right
        (13, 0, B_L),    // bunny hop left
        (11, 0, B_R),    // right+up
        (11, 0, B_L),    // left+up
        (7, 16, 0),      // neutral jump
        (10, s / 2, B_R), // jump right, reverse
        (10, s / 2, B_L), // jump left, reverse
        (6, s / 2 + 4, B_R), // roll then jump right
        (15, s / 2, B_R), // run then roll
    ];
    // Fine jump timing: jump at offset k (or on landing
    // after k), both directions, three hold lengths.
    for k in [0, 3, 6] {
        if k < s {
            v.push((3, k, B_R));
            v.push((3, k, B_L));
        }
    }
    for k in [0, 4] {
        if k < s {
            v.push((9, k, B_R)); // full-height
            v.push((4, k, B_R)); // short hop
        }
    }
    if s > 0 {
        v.push((9, 0, B_L));
    }
    // Wait-then-move / wait-then-jump: seesaw/platform
    // phase alignment without drifting off the gate.
    // v68: long waits for $0C door (60f half-period) and
    // $58 circular ball (102-512f/rev) phase alignment;
    // only reachable on long-seg lanes. v72: waits to
    // 300f for the $5D fan cycle (on 180f / off 120f,
    // first expiry off) at LZ2/LZ3/SLZ1 walls.
    for k in [
        3, 6, 10, 14, 20, 28, 36, 48, 60, 75, 90, 110, 130, 150, 180,
        210, 240, 300,
    ] {
        if k < s {
            v.push((16, k, B_R));
            v.push((16, k, B_L));
            v.push((17, k, B_R));
            v.push((17, k, B_L));
            v.push((17, k, 0));
        }
    }
    // v75: enemy-phase waits (patrol stop59, Roller
    // stop120, Bomb fuse143, BallHog 15f): wait-then-
    // move/jump at phase-aligned offsets, long lanes.
    for k in [15, 24, 32, 44, 59, 72, 96, 120, 143] {
        if k < s {
            v.push((16, k, B_R));
            v.push((16, k, B_L));
            v.push((17, k, B_R));
            v.push((17, k, B_L));
        }
    }
    // replan-a ride macros (jump/move then neutral).
    for k in [0, 4, 8] {
        if k < s {
            v.push((18, k, B_R));
            v.push((18, k, B_L));
            v.push((19, k, B_R));
            v.push((20, k, B_R));
            v.push((20, k, B_L));
        }
    }
    // v10: tap-and-stay positioning + jump-then-dir.
    for k in [2, 5, 9] {
        if k < s {
            v.push((21, k, B_R));
            v.push((21, k, B_L));
        }
    }
    for k in [6, 12] {
        if k < s {
            v.push((22, k, B_R));
            v.push((22, k, B_L));
        }
    }
    // v70: roll/run-up then jump at varied offsets
    // (SLZ ramp lip launch timing).
    for k in [10, 20, 30] {
        if k < s {
            v.push((6, k, B_R));
            v.push((6, k, B_L));
            v.push((9, k, B_R));
            v.push((9, k, B_L));
        }
    }
    // v77: momentum gap macros (MZ3/SLZ1/LZ2/LZ3
    // gates are run-up/slope/spindash jumps; short
    // hops fell into wrong-branch chambers).
    for k in [6, 12, 20, 30, 45] {
        if k < s {
            v.push((23, k, B_R));
            v.push((23, k, B_L));
            v.push((24, k, B_R));
            v.push((24, k, B_L));
            v.push((26, k, B_R));
            v.push((26, k, B_L));
        }
    }
    for k in [8, 16, 28] {
        if k + 12 < s {
            v.push((25, k, B_R));
            v.push((25, k, B_L));
        }
    }
    // v80: mechanism macros 27 push-then-stand /
    // 28 drop-reverse / 29 wait-then-push at the
    // exact-button/$52/stream walls (MZ1 $33->$32
    // s$80, LZ1 $32 s03, LZ2 spring/drop, SBZ1
    // $53/$6D, MZ3 $52/$46 shaft).
    for k in [0, 6, 12, 20, 32, 48, 72] {
        if k < s {
            v.push((27, k, B_R));
            v.push((27, k, B_L));
            v.push((28, k, B_R));
            v.push((28, k, B_L));
            v.push((29, k, B_R));
            v.push((29, k, B_L));
        }
    }
    // v81: macros 30 push-jump-stand / 31 spring-
    // steer-drop / 32 ride-wait-jump / 33 drop-under
    // at MZ1 button/$30-west, LZ1 lamp pit, LZ2
    // spring/$0C south, SBZ1 west-upper, MZ3 shaft.
    for k in [0, 8, 16, 28, 44, 64, 96] {
        if k < s {
            v.push((30, k, B_R));
            v.push((30, k, B_L));
            v.push((31, k, B_R));
            v.push((31, k, B_L));
            v.push((32, k, B_R));
            v.push((32, k, B_L));
            v.push((33, k, B_R));
            v.push((33, k, B_L));
        }
    }
    // v82: macros 34 climb-step / 35 spoke-ride /
    // 36 waypoint-ride / 37 spring-rebound at MZ1
    // $31/$2f climb wall3957, LZ1 lamp/$57, LZ2
    // spring1525/$0C south, SBZ1 west/upper/key,
    // MZ3 shaft/east1406.
    for k in [0, 6, 12, 20, 32, 48, 72, 110] {
        if k < s {
            v.push((34, k, B_R));
            v.push((34, k, B_L));
            v.push((35, k, B_R));
            v.push((35, k, B_L));
            v.push((36, k, B_R));
            v.push((36, k, B_L));
            v.push((37, k, B_R));
            v.push((37, k, B_L));
        }
    }
    // v83: macros 38 gate-wait-hop / 39 wall-steer-
    // hop / 40 drop-catch / 41 ride-exit at MZ1
    // $2f3936 climb, LZ1 $57/$61/button4336, LZ2
    // spring1525/$0C1224, SBZ1 $53/key8080/upper
    // 6752, MZ3 shaft1195/east1406.
    for k in [0, 6, 14, 24, 40, 64, 96, 140] {
        if k < s {
            v.push((38, k, B_R));
            v.push((38, k, B_L));
            v.push((39, k, B_R));
            v.push((39, k, B_L));
            v.push((40, k, B_R));
            v.push((40, k, B_L));
            v.push((41, k, B_R));
            v.push((41, k, B_L));
        }
    }
    // v84: macros 42 double-hop climb / 43 bounce-
    // steer / 44 roll-drop-catch / 45 stand-phase-
    // exit at MZ1 $2f3936,920, LZ1 $57/$61/button,
    // LZ2 spring1525/$0C1224, SBZ1 $53/key8080,
    // MZ3 $52/$46 shaft.
    for k in [0, 8, 18, 30, 48, 72, 110, 160] {
        if k < s {
            v.push((42, k, B_R));
            v.push((42, k, B_L));
            v.push((43, k, B_R));
            v.push((43, k, B_L));
            v.push((44, k, B_R));
            v.push((44, k, B_L));
            v.push((45, k, B_R));
            v.push((45, k, B_L));
        }
    }
    // v85: macros 46 momentum-gap / 47 spoke-ride-
    // exit / 48 collapsing-run / 49 upper-floor-hop
    // at MZ1 upper744, LZ1 $57 spoke, LZ2 spring
    // gap1528, SBZ1 $53 collapsing/slope, MZ3
    // upper1528 floor (wrong-branch ckpts dropped).
    for k in [0, 10, 22, 38, 60, 90, 135, 200] {
        if k < s {
            v.push((46, k, B_R));
            v.push((46, k, B_L));
            v.push((47, k, B_R));
            v.push((47, k, B_L));
            v.push((48, k, B_R));
            v.push((48, k, B_L));
            v.push((49, k, B_R));
            v.push((49, k, B_L));
        }
    }
    // v86: macros 50 gap-roll-launch / 51 spoke-
    // button / 52 west-spring-rebound / 53 plateau-
    // climb at corrected nav: MZ1 upper3477,716
    // gap384 band752 wall3957, LZ1 $57/$61/button
    // 4336, LZ2 west spring1528 ($0C enclosed),
    // SBZ1 ckpt7940,1320 wall8181 upper6752, MZ3
    // ckpt833,1356 shaft1195 boss6168 capsule6656.
    for k in [0, 12, 26, 44, 70, 105, 155, 230] {
        if k < s {
            v.push((50, k, B_R));
            v.push((50, k, B_L));
            v.push((51, k, B_R));
            v.push((51, k, B_L));
            v.push((52, k, B_R));
            v.push((52, k, B_L));
            v.push((53, k, B_R));
            v.push((53, k, B_L));
        }
    }
    // v87: macros 54 band-gap / 55 spoke-climb /
    // 56 spring-under / 57 shaft-stand at MZ1
    // elite3253,716 gap384, LZ1 trace3893,896,
    // LZ2 spring1517, SBZ1 ckpt8148 wall8181
    // trace1177, MZ3 ckpt833 shaft1195.
    for k in [0, 14, 30, 50, 80, 120, 175, 260] {
        if k < s {
            v.push((54, k, B_R));
            v.push((54, k, B_L));
            v.push((55, k, B_R));
            v.push((55, k, B_L));
            v.push((56, k, B_R));
            v.push((56, k, B_L));
            v.push((57, k, B_R));
            v.push((57, k, B_L));
        }
    }
    // v88: macros 58 climb-ledge / 59 pit-cross /
    // 60 spring-east / 61 shaft-east at MZ1
    // elite3253 gap384, LZ1 ckpt3891 trace3892,881,
    // LZ2 spring1517 nav45, SBZ1 reached8175,907
    // seg202 ->8213,744/8800,840, MZ3 ckpt833
    // shaft1195.
    for k in [0, 16, 34, 56, 88, 132, 190, 280] {
        if k < s {
            v.push((58, k, B_R));
            v.push((58, k, B_L));
            v.push((59, k, B_R));
            v.push((59, k, B_L));
            v.push((60, k, B_R));
            v.push((60, k, B_L));
            v.push((61, k, B_R));
            v.push((61, k, B_L));
        }
    }
    // v89: macros 62 gap-ride / 63 lamp-climb /
    // 64 spring-arc / 65 ledge-stand at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // trace3892,881, LZ2 spring1517 nav45, SBZ1
    // ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,953, MZ3 ckpt833 shaft1195.
    for k in [0, 18, 38, 62, 96, 145, 210, 310] {
        if k < s {
            v.push((62, k, B_R));
            v.push((62, k, B_L));
            v.push((63, k, B_R));
            v.push((63, k, B_L));
            v.push((64, k, B_R));
            v.push((64, k, B_L));
            v.push((65, k, B_R));
            v.push((65, k, B_L));
        }
    }
    // v90: macros 66 band-stand / 67 spoke-drop /
    // 68 spring-late / 69 shaft-ledge at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // trace3892,881, LZ2 spring1517 nav45, SBZ1
    // ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,953, MZ3 ckpt833 shaft1195.
    for k in [0, 20, 42, 68, 105, 160, 230, 340] {
        if k < s {
            v.push((66, k, B_R));
            v.push((66, k, B_L));
            v.push((67, k, B_R));
            v.push((67, k, B_L));
            v.push((68, k, B_R));
            v.push((68, k, B_L));
            v.push((69, k, B_R));
            v.push((69, k, B_L));
        }
    }
    // v91: macros 70 ride-stand / 71 button-drop /
    // 72 spring-early / 73 shaft-hop at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 22, 45, 72, 112, 170, 245, 360] {
        if k < s {
            v.push((70, k, B_R));
            v.push((70, k, B_L));
            v.push((71, k, B_R));
            v.push((71, k, B_L));
            v.push((72, k, B_R));
            v.push((72, k, B_L));
            v.push((73, k, B_R));
            v.push((73, k, B_L));
        }
    }
    // v92: macros 74 gap-wait / 75 pit-stand /
    // 76 spring-roll / 77 ledge-hop at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 24, 48, 78, 120, 182, 262, 385] {
        if k < s {
            v.push((74, k, B_R));
            v.push((74, k, B_L));
            v.push((75, k, B_R));
            v.push((75, k, B_L));
            v.push((76, k, B_R));
            v.push((76, k, B_L));
            v.push((77, k, B_R));
            v.push((77, k, B_L));
        }
    }
    // v93: macros 78 band-wait / 79 lamp-stand /
    // 80 spring-hop / 81 shaft-stand2 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 26, 52, 85, 130, 198, 285, 420] {
        if k < s {
            v.push((78, k, B_R));
            v.push((78, k, B_L));
            v.push((79, k, B_R));
            v.push((79, k, B_L));
            v.push((80, k, B_R));
            v.push((80, k, B_L));
            v.push((81, k, B_R));
            v.push((81, k, B_L));
        }
    }
    // v94: macros 82 gap-stand2 / 83 button-stand /
    // 84 spring-stand / 85 shaft-wait at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 28, 56, 92, 140, 212, 305, 450] {
        if k < s {
            v.push((82, k, B_R));
            v.push((82, k, B_L));
            v.push((83, k, B_R));
            v.push((83, k, B_L));
            v.push((84, k, B_R));
            v.push((84, k, B_L));
            v.push((85, k, B_R));
            v.push((85, k, B_L));
        }
    }
    // v95: macros 86 gap-stand3 / 87 button-stand2 /
    // 88 spring-stand2 / 89 shaft-wait2 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 30, 60, 98, 150, 225, 320, 475] {
        if k < s {
            v.push((86, k, B_R));
            v.push((86, k, B_L));
            v.push((87, k, B_R));
            v.push((87, k, B_L));
            v.push((88, k, B_R));
            v.push((88, k, B_L));
            v.push((89, k, B_R));
            v.push((89, k, B_L));
        }
    }
    // v96: macros 90 gap-stand4 / 91 button-stand3 /
    // 92 spring-stand3 / 93 shaft-wait3 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 32, 64, 104, 160, 240, 340, 500] {
        if k < s {
            v.push((90, k, B_R));
            v.push((90, k, B_L));
            v.push((91, k, B_R));
            v.push((91, k, B_L));
            v.push((92, k, B_R));
            v.push((92, k, B_L));
            v.push((93, k, B_R));
            v.push((93, k, B_L));
        }
    }
    // v97: macros 94 gap-stand5 / 95 button-stand4 /
    // 96 spring-stand4 / 97 shaft-wait4 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 34, 68, 110, 170, 255, 360, 525] {
        if k < s {
            v.push((94, k, B_R));
            v.push((94, k, B_L));
            v.push((95, k, B_R));
            v.push((95, k, B_L));
            v.push((96, k, B_R));
            v.push((96, k, B_L));
            v.push((97, k, B_R));
            v.push((97, k, B_L));
        }
    }

    // v98: macros 98 gap-stand6 / 100 button-stand5 /
    // 101 spring-stand5 / 102 shaft-wait5 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 36, 72, 116, 180, 270, 380, 550] {
        if k < s {
            v.push((98, k, B_R));
            v.push((98, k, B_L));
            v.push((100, k, B_R));
            v.push((100, k, B_L));
            v.push((101, k, B_R));
            v.push((101, k, B_L));
            v.push((102, k, B_R));
            v.push((102, k, B_L));
        }
    }
    // v99: macros 103 gap-stand7 / 104 button-stand6 /
    // 105 spring-stand6 / 106 shaft-wait6 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 38, 76, 122, 190, 285, 400, 575] {
        if k < s {
            v.push((103, k, B_R));
            v.push((103, k, B_L));
            v.push((104, k, B_R));
            v.push((104, k, B_L));
            v.push((105, k, B_R));
            v.push((105, k, B_L));
            v.push((106, k, B_R));
            v.push((106, k, B_L));
        }
    }
    // v100: macros 107 gap-stand8 / 108 button-stand7 /
    // 109 spring-stand7 / 110 shaft-wait7 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 40, 80, 128, 200, 300, 420, 600] {
        if k < s {
            v.push((107, k, B_R));
            v.push((107, k, B_L));
            v.push((108, k, B_R));
            v.push((108, k, B_L));
            v.push((109, k, B_R));
            v.push((109, k, B_L));
            v.push((110, k, B_R));
            v.push((110, k, B_L));
        }
    }

    // v101: macros 111 gap-stand9 / 112 button-stand8 /
    // 113 spring-stand8 / 114 shaft-wait8 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 42, 84, 134, 210, 315, 440, 630] {
        if k < s {
            v.push((111, k, B_R));
            v.push((111, k, B_L));
            v.push((112, k, B_R));
            v.push((112, k, B_L));
            v.push((113, k, B_R));
            v.push((113, k, B_L));
            v.push((114, k, B_R));
            v.push((114, k, B_L));
        }
    }

    // v102: macros 115 gap-ride10 / 116 button-ride9 /
    // 117 spring-ride9 / 118 shaft-ride9 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    for k in [0, 55, 110, 175, 270, 400, 560, 800] {
        if k < s {
            v.push((115, k, B_R));
            v.push((115, k, B_L));
            v.push((116, k, B_R));
            v.push((116, k, B_L));
            v.push((117, k, B_R));
            v.push((117, k, B_L));
            v.push((118, k, B_R));
            v.push((118, k, B_L));
        }
    }
    // v103: macros 119 gap-ride11 / 120 button-ride10 /
    // 121 spring-ride10 / 122 shaft-ride10 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195.
    // Seg-scale params (seg 4..60 in chain103).
    for k in [0, 2, 4, 7, 11, 16, 23, 32] {
        if k < s {
            v.push((119, k, B_R));
            v.push((119, k, B_L));
            v.push((120, k, B_R));
            v.push((120, k, B_L));
            v.push((121, k, B_R));
            v.push((121, k, B_L));
            v.push((122, k, B_R));
            v.push((122, k, B_L));
        }
    }

    // v104: macros 123 gap-ride12 / 124 button-ride11 /
    // 125 spring-ride11 / 126 shaft-ride11 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195 nav94.
    // Seg-scale params (seg 4..60 in chain104).
    for k in [1, 3, 5, 8, 12, 18, 26, 38] {
        if k < s {
            v.push((123, k, B_R));
            v.push((123, k, B_L));
            v.push((124, k, B_R));
            v.push((124, k, B_L));
            v.push((125, k, B_R));
            v.push((125, k, B_L));
            v.push((126, k, B_R));
            v.push((126, k, B_L));
        }
    }
    // v105: macros 127 gap-ride13 / 128 button-ride12 /
    // 129 spring-ride12 / 130 shaft-ride12 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195 nav94.
    // Seg-fit params (seg 4..60 in chain105).
    for k in [0, 1, 3, 6, 10, 15, 22, 32] {
        if k < s {
            v.push((127, k, B_R));
            v.push((127, k, B_L));
            v.push((128, k, B_R));
            v.push((128, k, B_L));
            v.push((129, k, B_R));
            v.push((129, k, B_L));
            v.push((130, k, B_R));
            v.push((130, k, B_L));
        }
    }


    // v106: macros 131 gap-ride14 / 132 button-ride13 /
    // 133 spring-ride13 / 134 shaft-ride13 at MZ1
    // 3253,716 nav14 gap384, LZ1 ckpt3891
    // pad4341,595 deaths1, LZ2 spring1517 nav45,
    // SBZ1 ckpt8175,907 seg202 ->8213,744/8800,840
    // final8181,950, MZ3 ckpt833 shaft1195 nav94/108.
    // Lane-fit params (seg4..30 with VOFF4 lanes).
    for k in [0, 1, 2, 4, 7, 11, 16] {
        if k < s {
            v.push((131, k, B_R));
            v.push((131, k, B_L));
            v.push((132, k, B_R));
            v.push((132, k, B_L));
            v.push((133, k, B_R));
            v.push((133, k, B_L));
            v.push((134, k, B_R));
            v.push((134, k, B_L));
        }
    }

    v
}


struct P5Elite {
    node: usize,
    progress: f64,
    sonic: Sonic,
    auto: Autopilot,
    lvl_loop: Vec<bool>,
    lvl_bounds: [i32; 4],
    lvl_water: i32,
    lvl_has_water: bool,
}


// replan-b: manhattan cell distance from SS player to the
// nearest emerald cell (ids $3B-$40), for SS-aware planner
// priority/progress. Without it SS progress never improved
// (level coords frozen), stagnation restarts kept resetting
// the SS search to the root elite, and no SS exit was found.
fn ss_emerald_cell_dist(sonic: &Sonic) -> Option<i32> {
    let ss = sonic.special.as_ref()?;
    let (pxf, pyf) = ss.player_pos();
    let (px, py) = (pxf >> 8, pyf >> 8);
    let cx = (px - 736).div_euclid(24);
    let cy = (py - 688).div_euclid(24);
    let grid = ss.grid();
    let mut best: Option<i32> = None;
    for y in 0..64i32 {
        for x in 0..64i32 {
            let id = grid[(y * 64 + x) as usize];
            if (0x3b..=0x40).contains(&id) {
                let d = (x - cx).abs() + (y - cy).abs();
                if best.map(|b| d < b).unwrap_or(true) {
                    best = Some(d);
                }
            }
        }
    }
    best
}


// replan-b: BFS distance-to-emerald field over the SS grid
// (GOAL/walls impassable, glass/bumpers passable), computed
// once per planner5 run. Manhattan distance trapped the SS
// search behind walls; this is the route-aware heuristic.
fn ss_nav_field(grid: &[u8]) -> Vec<i32> {
    let solid = |id: u8| -> bool {
        if id > 0x4e { return false; }
        !matches!(id, 0x00 | 0x25 | 0x28 | 0x2d..=0x30
            | 0x3a..=0x41 | 0x42..=0x4a)
    };
    let mut dist = vec![-1i32; 64 * 64];
    let mut queue: Vec<(i32, i32)> = Vec::new();
    for y in 0..64i32 {
        for x in 0..64i32 {
            let id = grid[(y * 64 + x) as usize];
            if (0x3b..=0x40).contains(&id) {
                dist[(y * 64 + x) as usize] = 0;
                queue.push((x, y));
            }
        }
    }
    let mut head = 0usize;
    while head < queue.len() {
        let (x, y) = queue[head];
        head += 1;
        let d = dist[(y * 64 + x) as usize];
        for (nx, ny) in [(x+1,y),(x-1,y),(x,y+1),(x,y-1)] {
            if nx < 0 || ny < 0 || nx >= 64 || ny >= 64 { continue; }
            let i = (ny * 64 + nx) as usize;
            if dist[i] >= 0 || solid(grid[i]) { continue; }
            let mut near_goal = false;
            for (gx, gy) in [(nx+1,ny),(nx-1,ny),(nx,ny+1),(nx,ny-1)] {
                if gx >= 0 && gy >= 0 && gx < 64 && gy < 64
                    && grid[(gy * 64 + gx) as usize] == 0x27 {
                    near_goal = true;
                }
            }
            dist[i] = d + 1 + if near_goal { 24 } else { 0 };
            queue.push((nx, ny));
        }
    }
    dist
}

fn ss_nav_dist(field: &[i32], sonic: &Sonic) -> Option<i32> {
    if field.len() != 64 * 64 { return None; }
    let ss = sonic.special.as_ref()?;
    let (pxf, pyf) = ss.player_pos();
    let cx = ((pxf >> 8) - 736).div_euclid(24).clamp(0, 63);
    let cy = ((pyf >> 8) - 688).div_euclid(24).clamp(0, 63);
    let mut best: Option<i32> = None;
    for dy in -1..=1i32 {
        for dx in -1..=1i32 {
            let (x, y) = (cx + dx, cy + dy);
            if x < 0 || y < 0 || x >= 64 || y >= 64 { continue; }
            let d = field[(y * 64 + x) as usize];
            if d >= 0 && best.map(|b| d < b).unwrap_or(true) {
                best = Some(d);
            }
        }
    }
    best
}

pub fn run_planner5(args: &Args, mut sonic: Sonic) {
    let start_zone = sonic.flow.zone;
    let start_act = sonic.flow.act;
    let (goal, goal_kind, lamps) = plan_goal(&sonic, args.giant_ring);
    let mut waypoints: Vec<(i32, i32)> =
        if args.plan_no_wp { Vec::new() } else { lamps.clone() };
    for part in args.plan_wp.split(';') {
        let mut it = part.split(',');
        if let (Some(x), Some(y)) = (it.next(), it.next()) {
            if let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>()) {
                waypoints.push((x, y));
            }
        }
    }
    // Route hints are ordered as given (a route may go
    // down then up); only dedup consecutive repeats.
    waypoints.dedup();
    let spawn_x = sonic.player.x_px();
    // v10 segment mode: --plan-target x y r focuses nav /
    // progress on the segment target and stops when a
    // child ends within r px of it (grounded or on an
    // object, so the next segment starts from a stable
    // state). Records chain via --plan-prefix.
    let nav_goal = match args.plan_target {
        Some((tx, ty, _)) => (tx, ty),
        None => goal,
    };
    let mut navs: Vec<NavField> = Vec::new();
    for wp in &waypoints {
        navs.push(NavField::build(&sonic, *wp));
    }
    navs.push(NavField::build(&sonic, nav_goal));
    let nav = &navs[navs.len() - 1];
    let batch = if args.plan_beam > 0 { args.plan_beam } else { 64 };
    let frontier_cap = if args.plan_frontier > 0 { args.plan_frontier } else { 6000 };
    println!(
        "planner5: zone {} act {} goal ({},{}) kind {} nav_start {:?} batch {} frontier {} seg {} max {} wall {} hweight {} fweight {} novelty {} noise {} visit_cap {} stagnate {} seed {} giant_ring {} waypoints {:?}",
        start_zone, start_act, goal.0, goal.1, goal_kind,
        nav.dist_at(sonic.player.x_px(), sonic.player.y_px()),
        batch, frontier_cap, args.plan_seg, args.plan_max, args.plan_wall,
        args.plan_hweight, args.plan_fweight, args.plan_novelty,
        args.plan_noise, args.plan_visit_cap, args.plan_stagnate,
        args.plan_seed, args.giant_ring as u8, waypoints
    );
    sonic.dev_fast = true;
    let mut auto0 = Autopilot::new();
    auto0.giant_ring = args.giant_ring;
    let mut pre: Vec<u8> = Vec::new();
    // With a prefix record, apply it from frame 0
    // exactly as replay does: idle pre-roll +
    // skip(pre) misaligns records whose first
    // inputs land during the title card (FZ
    // west escape at f195, card to ~f199, was
    // skipped and the prefix died at spawn).
    while args.plan_prefix.is_empty()
        && sonic.act_frames == 0 && sonic.flow.mode == 4 && pre.len() < 400 {
        apply_bits(&mut sonic, 0);
        sonic.tick();
        pre.push(0);
        auto0.frame += 1;
    }
    if let Some((wx, wy)) = args.warp {
        apply_warp(&mut sonic, wx, wy);
    }
    let mut prefix_inputs: Vec<u8> = Vec::new();
    let mut root_best_x = spawn_x;
    let mut root_max_rings: u16 = 0;
    // replan-b: track SS/boss state through the prefix so a
    // prefix ending inside the special stage (or after it)
    // seeds the root correctly; previously root always
    // claimed ss_entered=0/emeralds=0.
    let mut root_ss_entered = false;
    let mut root_ss_exited = false;
    let mut root_emeralds: u8 = 0;
    let mut root_rings_at_ss: u16 = 0;
    let mut root_boss_min: i32 = 99;
    if !args.plan_prefix.is_empty() {
        let text = std::fs::read_to_string(&args.plan_prefix).unwrap_or_default();
        prefix_inputs = parse_rle(&text);
        let mut prev_mode = sonic.flow.mode;
        let mut prev_rings: u16 = 0;
        for bits in prefix_inputs.iter().skip(pre.len()) {
            apply_bits(&mut sonic, *bits);
            sonic.tick();
            auto0.frame += 1;
            root_best_x = root_best_x.max(sonic.player.x_px());
            root_max_rings = root_max_rings.max(sonic.player.rings);
            if prev_mode != 5 && sonic.flow.mode == 5 {
                root_ss_entered = true;
                root_rings_at_ss = prev_rings;
            }
            if prev_mode == 5 && sonic.flow.mode != 5 {
                root_ss_exited = true;
                root_emeralds = sonic.flow.emeralds;
            }
            prev_mode = sonic.flow.mode;
            prev_rings = sonic.player.rings;
            if let Some(boss) = &sonic.boss {
                if (boss.hits_left as i32) < root_boss_min {
                    root_boss_min = boss.hits_left as i32;
                }
            }
        }
        println!(
            "planner5: prefix {} frames -> player ({},{}) best_x {} rings {} mode {} ss_entered {} ss_exited {} rings_at_ss {} emeralds {:06b} boss_min {}",
            prefix_inputs.len(), sonic.player.x_px(),
            sonic.player.y_px(), root_best_x, sonic.player.rings,
            sonic.flow.mode, root_ss_entered as u8,
            root_ss_exited as u8, root_rings_at_ss, root_emeralds,
            root_boss_min
        );
    }
    if !args.nav_probe.is_empty() {
        // v69 dev audit: nav distance of candidate route
        // points to the segment goal (heuristic only).
        for part in args.nav_probe.split(';') {
            let mut it = part.split(',');
            if let (Some(x), Some(y)) = (it.next(), it.next()) {
                if let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>()) {
                    println!("navprobe {},{} dist {:?} player ({},{}) goal {:?}",
                        x, y, navs[navs.len() - 1].dist_at(x, y),
                        sonic.player.x_px(), sonic.player.y_px(), nav_goal);
                }
            }
        }
        return;
    }
    if args.nav_path {
        let path = navs[navs.len() - 1].path_from(sonic.player.x_px(), sonic.player.y_px());
        println!("navpath: {} points goal {:?} player ({},{})", path.len(), nav_goal, sonic.player.x_px(), sonic.player.y_px());
        for (i, (x, y, d)) in path.iter().enumerate() {
            if true {
                println!("navpath {} {},{} d{}", i, x, y, d);
            }
        }
        return;
    }
    // replan-b: SS nav field from prefix SS grid, else from
    // the next special stage layout in ROM.
    let ss_nav: Vec<i32> = match &sonic.special {
        Some(ss) => ss_nav_field(ss.grid()),
        None if args.giant_ring && !sonic.rom.is_empty() => {
            let stage = sonic.flow.next_special_stage().unwrap_or(0) as usize;
            match sonic1::romdata::load_special_layout(&sonic.rom, stage) {
                Some(grid) => ss_nav_field(&grid),
                None => Vec::new(),
            }
        }
        None => Vec::new(),
    };
    let mut rom = std::mem::take(&mut sonic.rom);
    sonic.dev_strip_level = true;
    let mut shared_level = sonic.level.take();
    let pristine_level = shared_level.clone();
    let (root_lvl_loop, root_lvl_bounds, root_lvl_water, root_lvl_has_water) =
        match &shared_level {
            Some(l) => (
                l.loop_swapped.clone(),
                [l.boundary_left, l.boundary_right, l.boundary_top, l.boundary_bottom],
                l.water_level,
                l.has_water,
            ),
            None => (Vec::new(), [0; 4], 0, false),
        };
    // replan-c: --plan-wp-start keeps westward route
    // waypoints (SBZ2 teleporter escape) unskipped.
    WP_STRICT.store(args.plan_wp_start, std::sync::atomic::Ordering::Relaxed);
    let root_wp_idx = if args.plan_wp_start {
        0
    } else {
        waypoints
            .iter()
            .filter(|w| w.0 < sonic.player.x_px() - 320)
            .count()
    };
    let root_template_sonic = sonic.clone();
    let root_template_auto = auto0.clone();
    let root_frames = if prefix_inputs.is_empty() {
        pre.len() as u64
    } else {
        prefix_inputs.len() as u64
    };
    let root = P3Node {
        parent: -1,
        macro_idx: -1,
        seg_len: pre.len() as u16,
        px: sonic.player.x_px(),
        py: sonic.player.y_px(),
        rings: sonic.player.rings,
        mode: sonic.flow.mode,
        zone: sonic.flow.zone,
        act: sonic.flow.act,
        lives: sonic.flow.lives,
        sonic: Some(Box::new(sonic.clone())),
        auto: Some(Box::new(auto0.clone())),
        frames: root_frames,
        best_x: root_best_x,
        boss_min_hits: root_boss_min,
        ss_entered: root_ss_entered,
        ss_exited: root_ss_exited,
        emeralds: root_emeralds,
        rings_at_ss: root_rings_at_ss,
        max_rings: root_max_rings,
        wp_idx: root_wp_idx,
        flags: 0,
        lvl_loop: root_lvl_loop.clone(),
        lvl_bounds: root_lvl_bounds,
        lvl_water: root_lvl_water,
        lvl_has_water: root_lvl_has_water,
    };
    let macros = p5_macros(args.plan_seg);
    let t0 = std::time::Instant::now();
    let mut nodes: Vec<P3Node> = vec![root];
    let mut frontier: Vec<(f64, usize)> = vec![(0.0, 0)];
    let mut cell_visits: std::collections::HashMap<(i32, i32), u32> =
        std::collections::HashMap::new();
    let mut visited: std::collections::HashMap<(i32, i32, u8, u8, i32, i32, u8, u32), u32> =
        std::collections::HashMap::new();
    let mut expansions: u64 = 0;
    let mut generated: u64 = 0;
    let mut best_progress_node: usize = 0;
    let mut best_x_node: usize = 0;
    let mut best_progress: f64 = f64::MIN;
    let mut best_goal_dist: i32 = i32::MAX;
    let mut last_progress_exp: u64 = 0;
    let mut epoch: u64 = 0;
    let mut seed = args.plan_seed;
    let mut completed_node: Option<usize> = None;
    // Elite archive for stagnation restarts (root first).
    let mut elites: Vec<P5Elite> = vec![P5Elite {
        node: 0,
        progress: 0.0,
        sonic,
        auto: auto0,
        lvl_loop: root_lvl_loop,
        lvl_bounds: root_lvl_bounds,
        lvl_water: root_lvl_water,
        lvl_has_water: root_lvl_has_water,
    }];

    let priority_of = |sonic: &Sonic,
                       frames: u64,
                       wp_idx: usize,
                       boss_min: i32,
                       ss_entered: bool,
                       ss_exited: bool,
                       emeralds: u8,
                       max_rings: u16,
                       cell_visits: &std::collections::HashMap<(i32, i32), u32>,
                       seed: u64,
                       mi: usize,
                       bounds: [i32; 4]|
     -> f64 {
        // replan-e: mid-tube ($72) states score at the
        // tube destination; the path wraps y through
        // the level edge and nav there is unreachable,
        // which pruned every teleporter lineage.
        let (px, py) = match &sonic.teleport {
            Some(st) => sonic1::sonic::teleport_destination(st.subtype),
            None => (sonic.player.x_px(), sonic.player.y_px()),
        };
        let mut pr = frames as f64 * args.plan_fweight;
        if sonic.flow.mode == 5 {
            pr -= 30000.0;
            if let Some(ss) = &sonic.special {
                pr -= ss.rings() as f64 * 5.0;
                if ss.emerald_got() {
                    pr -= 50000.0;
                } else if let Some(d) = ss_nav_dist(&ss_nav, sonic)
                    .or_else(|| ss_emerald_cell_dist(sonic)) {
                    pr += d as f64 * 200.0;
                }
            }
            return pr;
        }
        if ss_exited {
            pr -= 60000.0;
            if emeralds != 0 {
                pr -= 40000.0;
            }
            return pr;
        }
        if ss_entered {
            pr -= 25000.0;
        }
        let wi = wp_idx.min(navs.len() - 1);
        let target = if wp_idx < waypoints.len() {
            waypoints[wp_idx]
        } else {
            nav_goal
        };
        match navs[wi].dist_at(px, py) {
            Some(d) => pr += d as f64 * args.plan_hweight,
            None => {
                let gd = (((target.0 - px) as f64).powi(2)
                    + ((target.1 - py) as f64).powi(2))
                .sqrt();
                pr += 3500.0 + gd * 0.55;
            }
        }
        // Weak goal-nav term even while targeting a
        // waypoint, so a passed/missed waypoint cannot
        // trap the frontier behind it.
        if wi + 1 < navs.len() {
            if let Some(d) = navs[navs.len() - 1].dist_at(px, py) {
                pr += d as f64 * args.plan_hweight * 0.18;
            }
        }
        // v10: Euclidean term so a nav-distance leak
        // through a wall/slab (goal_dist ~19 at the
        // MZ1 trap) cannot monopolise the frontier;
        // states actually nearer the waypoint win.
        let euclid = (((target.0 - px) as f64).powi(2)
            + ((target.1 - py) as f64).powi(2)).sqrt();
        // v76: when nav reaches the target, euclid at
        // full weight trapped the frontier on the wrong
        // side of walls (MZ2 upper 1140,1217 euclid274
        // nav62 beat west-under 716,1327 euclid~500
        // nav35; SLZ1 wall3804,977 nav136). Nav is the
        // route; euclid only breaks ties / covers leaks.
        let nav_ok = navs[wi].dist_at(px, py).is_some();
        pr += euclid * if nav_ok { 0.35 } else { 1.5 };
        pr -= wp_idx as f64 * 1200.0;
        pr -= px as f64 * 0.08;
        if py < 0 {
            // v10: ceiling-top running (SBZ3) is not
            // capture-proven; penalise so search finds
            // the intended route.
            pr += 9000.0 + (-py) as f64 * 40.0;
        }
        let lamps_passed = lamps.iter().filter(|l| px > l.0).count();
        pr -= lamps_passed as f64 * 150.0;
        if boss_min < 99 {
            // replan-c: boss hits dominate capsule nav
            // (LZ3 boss hovers east of the capsule; the
            // old past-goal penalty kept lineages west).
            pr -= ((if sonic.flow.zone == 6 { 16 } else { 8 }) - boss_min).max(0) as f64 * 7000.0;
            if boss_min == 0 {
                pr -= 12000.0;
            }
        }
        if let Some(boss) = &sonic.boss {
            if boss.state >= 2 {
                pr -= 6000.0;
            } else if boss.state == 1 {
                pr -= 6000.0;
                let bd = (((boss.x >> 8) - px) as f64).abs()
                    + (((boss.y >> 8) - py) as f64).abs();
                pr += bd.min(400.0) * 6.0; // capped: LZ chase boss flees away
            }
        }
        // replan-c: elevator proximity/riding bonus
        // (SLZ1/SLZ2 gates: waiting on/near a $59
        // elevator looks like stagnation to nav).
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive && o.id == 0x59 {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        pr -= 700.0 * prox + 150.0;
                        if sonic.player.on_object {
                            pr -= 500.0;
                        }
                    }
                }
            }
        }
        if sonic.player.on_object {
            pr -= 500.0;
        }
        // replan-a (dev-only): mechanism gates (MZ $2f/$30
        // platforms, $31 blocks, $32 buttons, SBZ $66 wheel,
        // $6f platforms) look like regression while waiting
        // for / riding them; reward proximity and especially
        // standing on one, else gate lineages are pruned.
        // replan-e: $72 tube mouths are narrow trigger
        // boxes against a wall; approaching states look
        // like a dead end to nav (gradient only 24 cells
        // through the tube) and were pruned at x1939,
        // 1px short of the s0 trigger.
        // v68: $0C flapping door (period subtype*60, solid
        // frame0 west only) and $58 spiked ball (osc/circular
        // hurt) are timing gates: waiting for the open/safe
        // phase looks like stagnation, so reward grounded
        // staging near them (outside the $58 hurt box) or
        // the wait lineage is pruned before the phase turns.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive && (o.id == 0x0c || o.id == 0x58) {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 192 && !sonic.player.airborne {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if o.id == 0x0c {
                            pr -= 800.0 * prox + 150.0;
                            if o.frame != 0 {
                                pr -= 400.0 * prox; // open phase
                            }
                        } else if dx > 40 {
                            pr -= 450.0 * prox + 80.0;
                        }
                    }
                }
            }
        }
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive && o.id == 0x72 && sonic.teleport.is_none() {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 224 && dy < 128 {
                        let prox = 1.0 - (dx as f64) / 224.0;
                        pr -= 1100.0 * prox + 200.0;
                        if dy < 40 {
                            pr -= 500.0 * prox;
                        }
                    }
                }
            }
        }
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive
                    && matches!(o.id, 0x15 | 0x2f | 0x30 | 0x31 | 0x32 | 0x33 | 0x41 | 0x46 | 0x52 | 0x53 | 0x56 | 0x57 | 0x59 | 0x5a | 0x5b | 0x5d | 0x5e | 0x61 | 0x63 | 0x66 | 0x67 | 0x68 | 0x69 | 0x6b | 0x6c | 0x6f | 0x70 | 0x71)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 160 && dy < 160 {
                        let prox = 1.0 - (dx as f64) / 160.0;
                        pr -= 350.0 * prox;
                        if sonic.player.on_object && dx < 80 && dy < 96 {
                            pr -= 700.0;
                        }
                    }
                }
            }
        }
        // v69: SBZ3 $61 steps + $57 spoke / $52 block, SLZ3 $5B staircase, $59
        // elevator, $53 collapsing floor, $5E seesaw and
        // $5D fan are the route mechanisms at the two
        // remaining walls. Generic proximity (350) was
        // swamped by nav/euclid terms, so lineages that
        // climbed onto a step / waited for the staircase
        // or elevator / rode fan wind looked like
        // regression and were pruned. Reward standing on,
        // landing above, or staging near them.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive
                    && matches!(o.id, 0x61 | 0x5b | 0x53 | 0x59 | 0x5e | 0x5d | 0x57 | 0x52 | 0x18 | 0x63 | 0x5f) // v73 conveyor/falling-plat/SLZ-plat
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        pr -= 650.0 * prox + 100.0;
                        if sonic.player.on_object && dx < 96 && dy < 128 {
                            pr -= 900.0;
                        } else if sonic.player.airborne
                            && py < o.y_px() && dx < 96 && dy < 192
                        {
                            pr -= 450.0 * prox; // landing above
                        } else if !sonic.player.airborne && dy < 96 {
                            pr -= 350.0 * prox; // grounded staging
                        }
                    }
                }
            }
        }
        // v75: patrol enemies exact (v73 Motobug, v74
        // Yadrin/Roller/Bomb/Batbrain/BallHog): phase
        // variants (walk/stop59, roll trigger/stop120,
        // fuse143, hang/swoop, ball15f) look like
        // stagnation or regression while waiting/bouncing,
        // and lineages were pruned at MZ/SLZ/LZ walls.
        // Reward airborne bounce approach above an enemy,
        // grounded staging outside the hurt box (wait for
        // phase), and rolling toward it; penalise grounded
        // non-rolling contact-range states (hurt imminent).
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive
                    && matches!(o.id, 0x40 | 0x50 | 0x43 | 0x5f | 0x55 | 0x1e | 0x20 | 0x60 | 0x78 | 0x41 | 0x42 | 0x44 | 0x14 | 0x1f | 0x22 | 0x2b | 0x2c | 0x2d)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 192 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 550.0 * prox + 80.0; // bounce approach
                        } else if sonic.player.rolling && dy < 64 {
                            pr -= 450.0 * prox + 60.0; // roll kill
                        } else if !sonic.player.airborne && (40..192).contains(&dx) && dy < 96 {
                            pr -= 380.0 * prox + 60.0; // phase staging
                        } else if !sonic.player.airborne && dx < 32 && dy < 40
                            && sonic.player.invincible_timer == 0 && !sonic.player.shield
                        {
                            pr += 350.0; // hurt imminent, no cover
                        }
                    }
                }
            }
        }
        // v72: $5D fan timing gate (exact sign/band in
        // v71): waiting out the off phase or staging
        // in the wind band looks like regression, and
        // the push is position-only (no velocity), so
        // grounded/airborne lineages in the band were
        // pruned at LZ2/LZ3/SLZ1. Reward staging near
        // a fan, extra when off (wait lineage) or in
        // the facing band while on (ride lineage).
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive && o.id == 0x5d {
                    let dx = px - o.x_px();
                    let dy = py - o.y_px();
                    if dx.abs() < 256 && dy.abs() < 192 {
                        let prox = 1.0 - (dx.abs() as f64) / 256.0;
                        pr -= 650.0 * prox + 100.0;
                        let d = if o.render_flip_x { dx } else { -dx };
                        if o.extra[0] != 0 {
                            if !sonic.player.airborne {
                                pr -= 500.0 * prox; // wait out off phase
                            }
                        } else if (-80..160).contains(&d)
                            && (-96..16).contains(&dy)
                        {
                            pr -= 700.0 * prox; // in wind band
                        }
                    }
                }
            }
        }
        // v76: MZ gate mechanisms. $32 button press /
        // $30 button platform lowered (extra[4] 144->0)
        // / $31 block sunk are progress that looks like
        // westward regression (MZ2 gate1621,845 button
        // 1551,856 platform1600,920; MZ3 lift1392,1052).
        // $41 horizontal spring approach (LZ2 spring
        // 1528,496 wall1517,506) and $60 orbit / $5a
        // moving block staging (SLZ1 wall3829,716,
        // SLZ3 seesaw1216,496) likewise.
        if sonic.objects.buttons_mask() != 0 {
            pr -= 900.0;
        }
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive
                    && matches!(o.id, 0x32 | 0x30 | 0x31 | 0x41 | 0x60 | 0x5a | 0x62)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        pr -= 650.0 * prox + 100.0;
                        if sonic.player.on_object && dx < 96 && dy < 128 {
                            pr -= 900.0;
                        } else if !sonic.player.airborne && dy < 96 {
                            pr -= 400.0 * prox;
                        }
                        if o.id == 0x30 && o.extra[4] < 144 {
                            pr -= 800.0;
                        }
                        if o.id == 0x41 && sonic.player.airborne
                            && dx < 96 && dy < 96
                        {
                            pr -= 500.0 * prox;
                        }
                    }
                }
            }
        }
        // v80: exact-button/$52/stream staging.
        // $33 pushed onto a >=$80 $32 (MZ1 button
        // 2768,1016 s$80 -> $31@2656,892 raised) and
        // $52 standing/trigger (MZ3 shaft1296,1464
        // s01, SBZ1 $52 s$39) look like westward
        // regression; reward $33-$32 alignment,
        // player on the push side, $31 raised
        // (offset xvel below travel), $52/$61/$56
        // standing or landing-above, $53/$6D SBZ
        // staging. Buttons mask already rewarded.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                let dx = (o.x_px() - px).abs();
                let dy = (o.y_px() - py).abs();
                if o.id == 0x33 && dx < 320 && dy < 256 {
                    // alignment to nearest button
                    let mut best = 9999i32;
                    for j in 0..128 {
                        if let Some(b) = sonic.objects.get(j) {
                            if b.alive && b.id == 0x32 {
                                let d = (b.x_px() - o.x_px()).abs()
                                    + (b.y_px() - o.y_px()).abs();
                                if d < best { best = d; }
                            }
                        }
                    }
                    if best < 320 {
                        pr -= 900.0 * (1.0 - best as f64 / 320.0) + 120.0;
                        if best <= 24 { pr -= 900.0; } // block on button
                    }
                    if !sonic.player.airborne && dy < 64 && dx < 64 {
                        pr -= 500.0; // push side contact
                    }
                    if o.standing { pr -= 700.0; }
                }
                if matches!(o.id, 0x52 | 0x61 | 0x56 | 0x53 | 0x6d | 0x64)
                    && dx < 256 && dy < 256
                {
                    let prox = 1.0 - (dx as f64) / 256.0;
                    pr -= 700.0 * prox + 100.0;
                    if o.standing || (sonic.player.on_object && dx < 96 && dy < 128) {
                        pr -= 1000.0;
                    } else if sonic.player.airborne && py < o.y_px() && dx < 96 {
                        pr -= 500.0 * prox; // landing above
                    } else if !sonic.player.airborne && dy < 96 {
                        pr -= 400.0 * prox; // grounded staging
                    }
                }
                if o.id == 0x31 && dx < 320 && dy < 320 {
                    // raised = offset below travel
                    if o.xvel < (o.extra[4] as i32) << 8 {
                        pr -= 700.0;
                    }
                    if o.standing { pr -= 800.0; }
                }
                if o.id == 0x32 && o.standing {
                    pr -= 1000.0; // standing on button
                }
            }
        }
        // v81: west/south mechanism staging that nav
        // penalises (MZ1 button2768/$31 via $30 west
        // nav240 vs ckpt211, LZ2 $0C1224 south nav301
        // vs spring250, SBZ1 upper6752 nav137 vs wall
        // 118, LZ1 lamp3896 pit, MZ3 $46 shaft step).
        // Reward $41 spring approach/launch, $0C open
        // phase, $30/$64/$65/$6F/$71 standing or
        // landing, $46 step standing, grounded west
        // of a $32/$33 pair (push side).
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                let dx = (o.x_px() - px).abs();
                let dy = (o.y_px() - py).abs();
                if o.id == 0x41 && dx < 224 && dy < 160 {
                    let prox = 1.0 - (dx as f64) / 224.0;
                    pr -= 800.0 * prox + 120.0;
                    if sonic.player.airborne && dx < 128 {
                        pr -= 600.0 * prox; // launched / steer
                    } else if !sonic.player.airborne && dy < 64 {
                        pr -= 500.0 * prox; // spring approach
                    }
                }
                if o.id == 0x0c && dx < 256 && dy < 192 {
                    let prox = 1.0 - (dx as f64) / 256.0;
                    pr -= 900.0 * prox + 150.0;
                    if o.frame != 0 { pr -= 700.0 * prox; }
                    if !sonic.player.airborne && dy < 96 {
                        pr -= 400.0 * prox;
                    }
                }
                if matches!(o.id, 0x30 | 0x64 | 0x65 | 0x6f | 0x71 | 0x46)
                    && dx < 256 && dy < 256
                {
                    let prox = 1.0 - (dx as f64) / 256.0;
                    pr -= 650.0 * prox + 80.0;
                    if o.standing || (sonic.player.on_object && dx < 96 && dy < 128) {
                        pr -= 1000.0;
                    } else if sonic.player.airborne && py < o.y_px() && dx < 96 {
                        pr -= 500.0 * prox;
                    }
                }
                if o.id == 0x33 && !sonic.player.airborne
                    && px < o.x_px() && dx < 96 && dy < 64
                {
                    pr -= 700.0; // west push side ($33->$32)
                }
            }
        }
        // v82: climb/spoke/waypoint staging. $2f
        // platform above MZ1 wall3957,852 (3936,920
        // s20) / upper chain2848,744, $57 spoke +
        // $63 conveyor LZ1/LZ2, $70/$6e/$6a SBZ1
        // upper6752/key8080 route, $51 MZ3 shaft
        // blocks, $16 LZ cork: standing/landing on
        // them looks like nav regression (west/up)
        // and lineages were pruned at the walls.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x2f | 0x57 | 0x63 | 0x70 | 0x6e | 0x6a | 0x51 | 0x16)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        pr -= 700.0 * prox + 90.0;
                        if o.standing
                            || (sonic.player.on_object && dx < 96 && dy < 128)
                        {
                            pr -= 1100.0;
                        } else if sonic.player.airborne
                            && py < o.y_px() && dx < 112
                        {
                            pr -= 550.0 * prox; // landing above
                        } else if !sonic.player.airborne && dy < 96 {
                            pr -= 400.0 * prox; // grounded staging
                        }
                    }
                }
            }
        }
        // v83: gate approach staging. $62 harpoon
        // (LZ1/LZ2), $54 fireball (MZ1/MZ3 climb),
        // $1e key (SBZ1 8080,780), $79 lamp (LZ1
        // 3896 pit), $36 spikes: waiting/bouncing
        // near them looks like stagnation and gate
        // lineages were pruned at the walls.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x62 | 0x54 | 0x1e | 0x79 | 0x36)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 550.0 * prox + 80.0; // bounce/landing above
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 450.0 * prox + 60.0; // grounded staging
                        } else if o.standing {
                            pr -= 800.0;
                        }
                    }
                }
            }
        }
        // v84: bounce/phase staging. $26 monitor
        // (MZ1 3952,861 bounce above wall3957),
        // $22/$13 MZ lava/fireball gates, $78
        // caterkiller / $55 batbrain bounce timing
        // on MZ1/MZ3/SBZ1 climbs: landing above or
        // staging outside hurt box was pruned as
        // stagnation at the five walls.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x26 | 0x22 | 0x13 | 0x78 | 0x55)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 600.0 * prox + 80.0; // bounce/landing above
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 450.0 * prox + 60.0; // grounded staging
                        } else if o.standing {
                            pr -= 800.0;
                        }
                    }
                }
            }
        }
        // v85: upper-route staging. $15 swinging /
        // $18 platform / $5a circling / $60 orbinaut
        // gates on MZ1 upper744, LZ1 spoke exit,
        // SBZ1 slope, MZ3 upper1528: staging/riding
        // was pruned at the five walls.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x15 | 0x18 | 0x5a | 0x60)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 600.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 450.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 800.0;
                        }
                    }
                }
            }
        }
        // v86: corrected-nav staging. $65/$64 LZ
        // bubble/door, $6d SBZ1 saw, $4c MZ3 block:
        // staging/riding at MZ1 band752, LZ1 button,
        // LZ2 west spring, SBZ1 wall8181, MZ3 shaft
        // was pruned as nav regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x65 | 0x64 | 0x6d | 0x4c)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 600.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 450.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 800.0;
                        }
                    }
                }
            }
        }
        // v87: wall-climb staging. $2a/$69/$6b/$6c
        // SBZ1 wall8181 climb (8176,780 nav39 vs
        // 8181,1177 nav130), MZ1 band752, LZ1/LZ2
        // spoke/spring, MZ3 shaft: staging/landing
        // was pruned as nav regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x2a | 0x69 | 0x6b | 0x6c)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v88: ledge/pit staging. $2c/$2d LZ
        // gates, $51 MZ3 blocks, $6e SBZ1 sparks:
        // staging/landing at MZ1 gap384, LZ1 lamp
        // pit, LZ2 spring1517, SBZ1 ledge8213,744,
        // MZ3 shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x2c | 0x2d | 0x51 | 0x6e)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v89: gap/lamp staging. $63 LZ falls,
        // $25 rings, $7d signpost, $3e capsule:
        // staging/landing at MZ1 gap384, LZ1 lamp
        // pit, LZ2 spring1517, SBZ1 ledge8213,744,
        // MZ3 shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x63 | 0x25 | 0x7d | 0x3e)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v90: band/shaft staging. $0d signpost,
        // $4b giant ring, $13 MZ bats, $22 MZ
        // buzz: staging/landing at MZ1 gap384,
        // LZ1 lamp pit, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was
        // pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x0d | 0x4b | 0x13 | 0x22)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v91: ride/button staging. $54 MZ fire,
        // $1e SBZ, $60 LZ, $4c MZ3: staging/
        // landing at MZ1 gap384, LZ1 button4336,
        // LZ2 spring1517, SBZ1 ledge8213,744,
        // MZ3 shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x54 | 0x1e | 0x60 | 0x4c)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v92: gap/pit staging. $47/$58/$66/$67:
        // staging/landing at MZ1 gap384, LZ1
        // button4336, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was
        // pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x47 | 0x58 | 0x66 | 0x67)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v93: band/lamp staging. $68/$41/$79/$73:
        // staging/landing at MZ1 gap384, LZ1
        // button4336, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was
        // pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x68 | 0x41 | 0x79 | 0x73)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v94: gap/button staging. $71/$30/$31/$53:
        // staging/landing at MZ1 gap384, LZ1
        // button4336, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was
        // pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x71 | 0x30 | 0x31 | 0x53)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v95: core mechanism staging. $32/$33/$52/$61:
        // button/block/oscillator/girder staging or
        // landing at MZ1 gap384, LZ1 button4336,
        // LZ2 spring1517, SBZ1 ledge8213,744,
        // MZ3 shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x32 | 0x33 | 0x52 | 0x61)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v96: travel/spoke/spring/shaft staging.
        // $2f/$57/$41/$46: travel-platform, spoke,
        // spring and shaft-step staging or landing
        // at MZ1 gap384, LZ1 button4336, LZ2
        // spring1517, SBZ1 ledge8213,744, MZ3
        // shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x2f | 0x57 | 0x41 | 0x46)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v97: girder/spring/collapsing/oscillator
        // staging. $61/$41/$53/$52: girder, spring,
        // collapsing-platform and oscillator staging
        // or landing at MZ1 gap384, LZ1 button4336,
        // LZ2 spring1517, SBZ1 ledge8213,744, MZ3
        // shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x61 | 0x41 | 0x53 | 0x52)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v98: spoke/button/oscillator/girder
        // staging. $57/$33/$52/$61: spoke, button,
        // oscillator and girder staging or landing
        // at MZ1 gap384, LZ1 button4336, LZ2
        // spring1517, SBZ1 ledge8213,744, MZ3
        // shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x57 | 0x33 | 0x52 | 0x61)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v99: spring/oscillator/girder/spoke
        // staging. $41/$52/$61/$57: spring,
        // oscillator, girder and spoke staging or
        // landing at MZ1 gap384, LZ1 button4336,
        // LZ2 spring1517, SBZ1 ledge8213,744, MZ3
        // shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x41 | 0x52 | 0x61 | 0x57)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v100: button/girder/spoke/spring
        // staging. $33/$61/$57/$41: button, girder,
        // spoke and spring staging or landing
        // at MZ1 gap384, LZ1 button4336, LZ2
        // spring1517, SBZ1 ledge8213,744, MZ3
        // shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x33 | 0x61 | 0x57 | 0x41)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v101: travel/shaft/collapsing/button
        // staging. $2f/$46/$53/$32: travel-platform,
        // shaft-step, collapsing-platform and button
        // staging or landing at MZ1 gap384, LZ1
        // button4336, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was pruned
        // as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x2f | 0x46 | 0x53 | 0x32)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 256 && dy < 256 {
                        let prox = 1.0 - (dx as f64) / 256.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 112 {
                            pr -= 650.0 * prox + 80.0;
                        } else if !sonic.player.airborne && (40..224).contains(&dx) && dy < 128 {
                            pr -= 500.0 * prox + 60.0;
                        } else if o.standing {
                            pr -= 900.0;
                        }
                    }
                }
            }
        }
        // v102: spoke/button/shaft/collapsing
        // staging. $57/$33/$46/$53: spoke, button,
        // shaft-step and collapsing-platform
        // staging or landing at MZ1 gap384, LZ1
        // button4336, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was pruned
        // as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x57 | 0x33 | 0x46 | 0x53)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 272 && dy < 272 {
                        let prox = 1.0 - (dx as f64) / 272.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 120 {
                            pr -= 675.0 * prox + 85.0;
                        } else if !sonic.player.airborne && (40..240).contains(&dx) && dy < 136 {
                            pr -= 525.0 * prox + 65.0;
                        } else if o.standing {
                            pr -= 925.0;
                        }
                    }
                }
            }
        }
        // v103: button/spring/platform/girder
        // staging. $32/$41/$2f/$61: button, spring,
        // travel-platform and girder staging or
        // landing at MZ1 gap384, LZ1 button4336,
        // LZ2 spring1517, SBZ1 ledge8213,744, MZ3
        // shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x32 | 0x41 | 0x2f | 0x61)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 288 && dy < 288 {
                        let prox = 1.0 - (dx as f64) / 288.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 128 {
                            pr -= 700.0 * prox + 90.0;
                        } else if !sonic.player.airborne && (40..256).contains(&dx) && dy < 144 {
                            pr -= 550.0 * prox + 70.0;
                        } else if o.standing {
                            pr -= 950.0;
                        }
                    }
                }
            }
        }

        // v104: collapsing/oscillator/spoke/button
        // staging. $46/$53/$57/$33: collapsing-platform,
        // oscillator, spoke and button staging or
        // landing at MZ1 gap384, LZ1 button4336,
        // LZ2 spring1517, SBZ1 ledge8213,744, MZ3
        // shaft1195 was pruned as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x46 | 0x53 | 0x57 | 0x33)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 296 && dy < 296 {
                        let prox = 1.0 - (dx as f64) / 296.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 132 {
                            pr -= 720.0 * prox + 95.0;
                        } else if !sonic.player.airborne && (42..262).contains(&dx) && dy < 148 {
                            pr -= 560.0 * prox + 75.0;
                        } else if o.standing {
                            pr -= 970.0;
                        }
                    }
                }
            }
        }
        // v105: oscillator/platform/button/collapsing
        // staging. $52/$2f/$32/$53: oscillator,
        // travel-platform, button and collapsing-
        // platform staging or landing at MZ1 gap384,
        // LZ1 button4336, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was pruned
        // as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x52 | 0x2f | 0x32 | 0x53)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 304 && dy < 304 {
                        let prox = 1.0 - (dx as f64) / 304.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 136 {
                            pr -= 740.0 * prox + 100.0;
                        } else if !sonic.player.airborne && (44..270).contains(&dx) && dy < 152 {
                            pr -= 580.0 * prox + 80.0;
                        } else if o.standing {
                            pr -= 990.0;
                        }
                    }
                }
            }
        }

        // v106: button/girder/spoke/shaft staging.
        // $33/$61/$57/$46: button, girder, spoke and
        // shaft-step staging or landing at MZ1 gap384,
        // LZ1 button4336, LZ2 spring1517, SBZ1
        // ledge8213,744, MZ3 shaft1195 was pruned
        // as regression.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if !o.alive { continue; }
                if matches!(o.id, 0x33 | 0x61 | 0x57 | 0x46)
                {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 312 && dy < 312 {
                        let prox = 1.0 - (dx as f64) / 312.0;
                        if sonic.player.airborne && py < o.y_px() && dx < 140 {
                            pr -= 760.0 * prox + 105.0;
                        } else if !sonic.player.airborne && (46..278).contains(&dx) && dy < 156 {
                            pr -= 600.0 * prox + 85.0;
                        } else if o.standing {
                            pr -= 1010.0;
                        }
                    }
                }
            }
        }
        // replan-a: boss dead -> capsule switch is east;
        // reward closing on the goal x directly.
        if boss_min == 0 {
            pr += (goal.0 - px).abs() as f64 * 3.0;
            pr += (goal.1 - py).abs() as f64 * 1.5;
        }
        // Seesaw double-trigger (SLZ): ball starts right,
        // first stand launches Sonic left; only after the
        // ~66f ball flight flips it left does a stand
        // launch right. Reward staying near a triggered
        // or flipped seesaw, else the leftward launch and
        // wait look like pure regression and the lineage
        // is pruned before the second stand.
        for idx in 0..128 {
            if let Some(o) = sonic.objects.get(idx) {
                if o.alive && o.id == 0x5e && o.extra[2] == 0 {
                    let dx = (o.x_px() - px).abs();
                    let dy = (o.y_px() - py).abs();
                    if dx < 384 && dy < 320 {
                        let prox = 1.0 - (dx as f64) / 384.0;
                        if o.extra[1] < 0 && o.extra[0] == 0 {
                            pr -= 900.0 * prox + 200.0;
                        } else if o.extra[0] > 0 {
                            pr -= 550.0 * prox + 100.0;
                        }
                    }
                }
            }
        }
        if px > goal.0 - 160 && py > goal.1 + 320 {
            pr += 8000.0 + (py - goal.1) as f64 * 4.0;
        }
        // Below the act boundary is a pit fall, not
        // progress (SBZ1 best_x was a fall to y2034,
        // bounds B1824, nav dist still low).
        if py > bounds[3] {
            pr += 6000.0 + (py - bounds[3]) as f64 * 8.0;
        }
        // replan-b: underwater air is a hard resource; LZ
        // lineages that dawdle drown at the x3653 gate and
        // the frontier exhausts. Reward remaining air.
        if sonic.player.underwater {
            pr -= sonic.player.drown_timer as f64 * 2.0;
        }
        let rings = sonic.player.rings as f64;
        if args.giant_ring {
            pr -= rings.min(64.0) * 110.0;
            pr -= (max_rings as f64).min(64.0) * 25.0;
        } else {
            pr -= rings.min(50.0) * args.plan_rings_weight * 2.5;
        }
        let spd = (sonic.player.gsp.abs().min(4096) as f64) / 256.0;
        pr -= spd * 16.0;
        // v70: SLZ girder ramps need carried speed; a
        // fast grounded state on a slope / a launched
        // airborne state is progress even when nav/euclid
        // momentarily worsen, else ramp lineages are
        // pruned at the layer wall.
        if !sonic.player.airborne && sonic.player.gsp.abs() > 1024 {
            pr -= (sonic.player.gsp.abs() - 1024) as f64 * 0.35;
            if sonic.player.angle != 0 {
                pr -= 350.0;
            }
        }
        if sonic.player.airborne && sonic.player.yvel < -1024 {
            pr -= (-sonic.player.yvel - 1024) as f64 * 0.25;
        }
        if sonic.player.airborne && sonic.player.yvel > 1024 {
            pr += (sonic.player.yvel - 1024) as f64 / 6.0;
        }
        if sonic.player.shield {
            pr -= 60.0;
        }
        if sonic.player.invincible_timer > 0 {
            pr -= 120.0;
        }
        let cell = (px.div_euclid(96), py.div_euclid(96));
        let cv = cell_visits.get(&cell).copied().unwrap_or(0);
        pr += (cv.min(30) as f64) * args.plan_novelty;
        if seed != 0 && args.plan_noise > 0.0 {
            let mut h = seed
                .wrapping_mul(0x9E3779B97F4A7C15)
                ^ ((px as i64 as u64).wrapping_mul(0xBF58476D1CE4E5B9))
                ^ ((py as i64 as u64).wrapping_mul(0x94D049BB133111EB))
                ^ ((mi as u64).wrapping_mul(0x2545F4914F6CDD1D));
            h ^= h >> 29;
            h = h.wrapping_mul(0xBF58476D1CE4E5B9);
            h ^= h >> 32;
            pr += ((h % 1600) as f64 - 800.0) / 800.0 * args.plan_noise;
        }
        pr
    };

    while completed_node.is_none()
        && t0.elapsed().as_secs() <= args.plan_wall
        && !frontier.is_empty()
    {
        // Stagnation restart: reseed frontier from elites
        // with a new seed and decayed visit counts. The
        // arena/parents are kept, so records still
        // reconstruct from the root through the elite.
        if args.plan_stagnate > 0
            && expansions > 0
            && expansions - last_progress_exp >= args.plan_stagnate
        {
            epoch += 1;
            seed = args.plan_seed.wrapping_add(epoch.wrapping_mul(7919));
            for v in cell_visits.values_mut() {
                *v /= 4;
            }
            for v in visited.values_mut() {
                *v /= 4;
            }
            for &(_, id) in &frontier {
                nodes[id].sonic = None;
                nodes[id].auto = None;
            }
            frontier.clear();
            let elite_snapshot: Vec<(usize, f64)> =
                elites.iter().map(|e| (e.node, e.progress)).collect();
            for (ei, (enode, _)) in elite_snapshot.iter().enumerate() {
                let e = &elites[ei];
                let src = &nodes[*enode];
                let node = P3Node {
                    parent: *enode as i32,
                    macro_idx: -2, // restart clone, no inputs
                    seg_len: 0,
                    px: src.px,
                    py: src.py,
                    rings: src.rings,
                    mode: src.mode,
                    zone: src.zone,
                    act: src.act,
                    lives: src.lives,
                    sonic: Some(Box::new(e.sonic.clone())),
                    auto: Some(Box::new(e.auto.clone())),
                    frames: src.frames,
                    best_x: src.best_x,
                    boss_min_hits: src.boss_min_hits,
                    ss_entered: src.ss_entered,
                    ss_exited: src.ss_exited,
                    emeralds: src.emeralds,
                    rings_at_ss: src.rings_at_ss,
                    max_rings: src.max_rings,
                    wp_idx: src.wp_idx,
                    flags: src.flags,
                    lvl_loop: e.lvl_loop.clone(),
                    lvl_bounds: e.lvl_bounds,
                    lvl_water: e.lvl_water,
                    lvl_has_water: e.lvl_has_water,
                };
                nodes.push(node);
                let cid = nodes.len() - 1;
                let pr = priority_of(
                    &e.sonic, nodes[cid].frames, nodes[cid].wp_idx,
                    nodes[cid].boss_min_hits, nodes[cid].ss_entered,
                    nodes[cid].ss_exited, nodes[cid].emeralds,
                    nodes[cid].max_rings, &cell_visits, seed, ei,
                    nodes[cid].lvl_bounds,
                );
                frontier.push((pr, cid));
            }
            last_progress_exp = expansions;
            let b = &nodes[best_progress_node];
            println!(
                "planner5: epoch {} restart elites {} expansions {} best player ({},{}) best_x {} frames {} boss_min {} goal_dist {} wall_s {:.1}",
                epoch, frontier.len(), expansions, b.px, b.py,
                b.best_x, b.frames, b.boss_min_hits, best_goal_dist,
                t0.elapsed().as_secs_f64()
            );
            continue;
        }
        // Select expansion batch: best priority, per-cell
        // cap so one lineage area cannot fill the batch.
        frontier.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut to_expand: Vec<usize> = Vec::new();
        let mut rest: Vec<(f64, usize)> = Vec::new();
        let mut batch_cells: std::collections::HashMap<(i32, i32), u32> =
            std::collections::HashMap::new();
        let prio_quota = (batch / 2).max(1);
        let mut deferred: Vec<(f64, usize)> = Vec::new();
        for (pr, id) in frontier.drain(..) {
            if to_expand.len() < prio_quota {
                let cell = (nodes[id].px.div_euclid(96), nodes[id].py.div_euclid(96));
                let c = batch_cells.get(&cell).copied().unwrap_or(0);
                if c < 10 {
                    *batch_cells.entry(cell).or_insert(0) += 1;
                    to_expand.push(id);
                    continue;
                }
            }
            deferred.push((pr, id));
        }
        // Reserve batch slots: best per route band, then
        // furthest progress, then priority fill. A single
        // route (e.g. SLZ3 middle spring wall) must not
        // monopolise expansion while upper/lower lineages
        // sit unexpanded in the frontier.
        {
            let mut chosen: std::collections::HashSet<usize> =
                to_expand.iter().copied().collect();
            // Island reserve: round-robin over
            // (wp_idx, y-band) islands so each route
            // keeps expanding even when one route's
            // nav priority dominates the frontier.
            let mut islands: std::collections::HashMap<(usize, i32), Vec<usize>> =
                std::collections::HashMap::new();
            let mut island_order: Vec<(usize, i32)> = Vec::new();
            for &(_, id) in &deferred {
                if chosen.contains(&id) {
                    continue;
                }
                let key = (nodes[id].wp_idx, nodes[id].py.div_euclid(384));
                if !islands.contains_key(&key) {
                    island_order.push(key);
                }
                islands.entry(key).or_default().push(id);
            }
            let mut island_pos: std::collections::HashMap<(usize, i32), usize> =
                std::collections::HashMap::new();
            while to_expand.len() < batch * 17 / 20 {
                let mut took = false;
                for key in &island_order {
                    if to_expand.len() >= batch * 17 / 20 {
                        break;
                    }
                    let pos = island_pos.entry(*key).or_insert(0);
                    if let Some(ids) = islands.get(key) {
                        while *pos < ids.len() && chosen.contains(&ids[*pos]) {
                            *pos += 1;
                        }
                        if *pos < ids.len() {
                            let id = ids[*pos];
                            *pos += 1;
                            chosen.insert(id);
                            to_expand.push(id);
                            took = true;
                        }
                    }
                }
                if !took {
                    break;
                }
            }
            let mut by_x: Vec<usize> = deferred.iter().map(|d| d.1).collect();
            by_x.sort_by_key(|&id| {
                std::cmp::Reverse(
                    nodes[id].wp_idx as i64 * 20000 + nodes[id].best_x as i64,
                )
            });
            for id in by_x {
                if to_expand.len() >= batch * 19 / 20 {
                    break;
                }
                if chosen.insert(id) {
                    to_expand.push(id);
                }
            }
            for &(_, id) in &deferred {
                if to_expand.len() >= batch {
                    break;
                }
                if chosen.insert(id) {
                    to_expand.push(id);
                }
            }
            for (pr, id) in deferred {
                if !chosen.contains(&id) {
                    rest.push((pr, id));
                }
            }
        }
        frontier = rest;
        for nid in to_expand {
            if nodes[nid].frames > args.plan_max {
                nodes[nid].sonic = None;
                nodes[nid].auto = None;
                continue;
            }
            let parent_sonic = match nodes[nid].sonic.take() {
                Some(s) => *s,
                None => continue,
            };
            let parent_auto = match nodes[nid].auto.take() {
                Some(a) => *a,
                None => continue,
            };
            let parent_frames = nodes[nid].frames;
            expansions += 1;
            for (mi, &(kind, param, dir_bit)) in macros.iter().enumerate() {
                // replan-e: mid-tube ($72) inputs are
                // ignored; all macros yield the identical
                // child and the visited cap then kills the
                // lineage. Expand one wait macro only.
                if parent_sonic.teleport.is_some()
                    && !(kind == 2 && dir_bit == 0)
                {
                    continue;
                }
                let mut st = RollState {
                    sonic: parent_sonic.clone(),
                    auto: parent_auto.clone(),
                    inputs: Vec::new(),
                    deaths: 0,
                    best_x: nodes[nid].best_x,
                    boss_min_hits: nodes[nid].boss_min_hits,
                    ss_entered: nodes[nid].ss_entered,
                    ss_exited: nodes[nid].ss_exited,
                    emeralds: nodes[nid].emeralds,
                    rings_at_ss: nodes[nid].rings_at_ss,
                    max_rings: nodes[nid].max_rings,
                    path: Vec::new(),
                    wp_idx: nodes[nid].wp_idx,
                    waypoints: waypoints.clone(),
                };
                st.sonic.rom = std::mem::take(&mut rom);
                if let Some(l) = &mut shared_level {
                    l.loop_swapped = nodes[nid].lvl_loop.clone();
                    l.boundary_left = nodes[nid].lvl_bounds[0];
                    l.boundary_right = nodes[nid].lvl_bounds[1];
                    l.boundary_top = nodes[nid].lvl_bounds[2];
                    l.boundary_bottom = nodes[nid].lvl_bounds[3];
                    l.water_level = nodes[nid].lvl_water;
                    l.has_water = nodes[nid].lvl_has_water;
                }
                st.sonic.level = shared_level.take();
                apply_macro(&mut st, kind, param, dir_bit, args.plan_seg);
                rom = std::mem::take(&mut st.sonic.rom);
                let same_act = st.sonic.flow.zone == start_zone
                    && st.sonic.flow.act == start_act;
                let (child_lvl_loop, child_lvl_bounds, child_lvl_water, child_lvl_has_water) =
                    if same_act {
                        match st.sonic.level.take() {
                            Some(l) => {
                                let f = (
                                    l.loop_swapped.clone(),
                                    [l.boundary_left, l.boundary_right, l.boundary_top, l.boundary_bottom],
                                    l.water_level,
                                    l.has_water,
                                );
                                shared_level = Some(l);
                                f
                            }
                            None => {
                                shared_level = pristine_level.clone();
                                (nodes[nid].lvl_loop.clone(), nodes[nid].lvl_bounds, nodes[nid].lvl_water, nodes[nid].lvl_has_water)
                            }
                        }
                    } else {
                        st.sonic.level = None;
                        shared_level = pristine_level.clone();
                        (nodes[nid].lvl_loop.clone(), nodes[nid].lvl_bounds, nodes[nid].lvl_water, nodes[nid].lvl_has_water)
                    };
                generated += 1;
                let frames = parent_frames + st.inputs.len() as u64;
                if frames > args.plan_max {
                    continue;
                }
                let mut done = plan_completed(
                    &st.sonic, start_zone, start_act, args.giant_ring, st.ss_exited,
                );
                // v11: segment target stop (planner4 had
                // it, planner5 only used it as nav goal,
                // so segment lanes burned full wall after
                // reaching the target). Stable states only:
                // grounded or on an object, deaths 0.
                if let Some((tx, ty, tr)) = args.plan_target {
                    if st.deaths == 0
                        && st.sonic.flow.mode == 4
                        && st.sonic.flow.zone == start_zone
                        && st.sonic.flow.act == start_act
                        && (st.sonic.player.x_px() - tx).abs() <= tr
                        && (st.sonic.player.y_px() - ty).abs() <= tr
                        && (!st.sonic.player.airborne
                            || st.sonic.player.on_object)
                    {
                        done = true;
                    }
                }
                if st.deaths > 0 && !done {
                    continue;
                }
                if !done && st.sonic.player.y_px() < 0 {
                    // v10: prune ceiling-top states; not
                    // capture-proven (SBZ3 MAME wall).
                    continue;
                }
                let mode = st.sonic.flow.mode;
                if (mode == 8 || mode == 1 || mode == 3) && !done {
                    continue;
                }
                if args.giant_ring && mode == 6 && !st.ss_exited {
                    continue;
                }
                if args.plan_require_emerald && st.ss_exited && st.emeralds == 0 {
                    continue;
                }
                if mode == 4 && st.sonic.teleport.is_none()
                    && st.sonic.player.airborne && st.sonic.player.yvel > 0
                    && st.sonic.player.y_px() > child_lvl_bounds[3] + 96
                {
                    continue;
                }
                // replan-b: node coords are SS coords in
                // mode 5 so batch islands, frontier prune
                // reserves, elites and novelty cells keep
                // SS positional diversity (level coords are
                // frozen in SS and collapsed all reserves).
                let (px, py) = if mode == 5 {
                    match &st.sonic.special {
                        Some(ss) => {
                            let (sx, sy) = ss.player_pos();
                            (sx >> 8, sy >> 8)
                        }
                        None => (st.sonic.player.x_px(),
                                 st.sonic.player.y_px()),
                    }
                } else {
                    (st.sonic.player.x_px(), st.sonic.player.y_px())
                };
                let child_flags = (st.sonic.player.airborne as u8)
                    | ((st.sonic.player.rolling as u8) << 1)
                    | ((st.sonic.player.on_object as u8) << 2)
                    | ((st.sonic.teleport.is_some() as u8) << 3);
                // Visited cap with velocity + time phase:
                // exact-ish duplicates are pruned, timing
                // variants at a gate are not.
                if !done && args.plan_visit_cap > 0
                    && st.sonic.teleport.is_none()
                {
                    // Nearby mechanism state signature:
                    // returning to a seesaw/elevator/
                    // trapdoor after it flips is a new
                    // state, not a duplicate.
                    let mut sig: u8 = 0;
                    for idx in 0..128 {
                        if let Some(o) = st.sonic.objects.get(idx) {
                            if o.alive
                                && matches!(o.id, 0x18 | 0x5f | 0x5e | 0x59 | 0x69 | 0x6c | 0x70 | 0x5b | 0x52 | 0x5a | 0x2f | 0x30 | 0x31 | 0x32 | 0x66 | 0x6f | 0x6b | 0x67 | 0x15 | 0x53 | 0x33 | 0x46 | 0x56 | 0x57 | 0x64 | 0x6d | 0x5d | 0x61 | 0x63 | 0x68 | 0x71 | 0x58 | 0x0c | 0x47 | 0x41 | 0x65 | 0x6e | 0x6a | 0x51 | 0x16 | 0x13 | 0x62 | 0x54 | 0x1e | 0x79 | 0x36 | 0x26 | 0x22 | 0x78 | 0x55 | 0x60 | 0x4c | 0x2a | 0x2c | 0x2d | 0x25 | 0x7d | 0x3e | 0x0d | 0x4b)
                                && (o.x_px() - px).abs() < 288
                                && (o.y_px() - py).abs() < 288
                            {
                                sig ^= (o.id.wrapping_mul(31))
                                    ^ ((o.extra[0] / 16) as u8).wrapping_mul(7)
                                    ^ (o.extra[1] as u8).wrapping_mul(13)
                                    ^ o.routine.wrapping_mul(3)
                                    // v10: mechanism travel
                                    // state (platform offset /
                                    // block sink / door slide)
                                    // and coarse position, so
                                    // same player cell with the
                                    // platform up vs lowered is
                                    // not a duplicate.
                                    ^ ((o.extra[4] / 16) as u8).wrapping_mul(17)
                                    ^ (o.extra[5] as u8).wrapping_mul(19)
                                    ^ ((o.y_px() / 32) as u8).wrapping_mul(23)
                                    ^ ((o.x_px() / 32) as u8).wrapping_mul(29)
                                    // v69: finer mechanism phase
                                    // ($59 elevator / $5B step /
                                    // $61 sink / $53 fall travel
                                    // in 8px steps, timer/frame)
                                    // so phase variants at a
                                    // step/elevator/seesaw gate
                                    // are not pruned as dupes.
                                    ^ ((o.y_px() / 8) as u8).wrapping_mul(41)
                                    ^ ((o.x_px() / 8) as u8).wrapping_mul(43)
                                    ^ ((o.timer / 8) as u8).wrapping_mul(47)
                                    ^ o.frame.wrapping_mul(53);
                            }
                        }
                    }
                    // replan-b: in the special stage the
                    // level player coords/vel are frozen, so
                    // the plain key collapsed every SS state
                    // into a few buckets and the visit cap
                    // pruned the SS lineage before exit.
                    // Key SS states on SS pos/vel instead.
                    // replan-b: SS maze angle + emerald/rings
                    // are critical state; same pos/vel at a
                    // different rotation has a different future.
                    // v72: $5D fan phase finer than the
                    // generic timer/8: on/off flag +
                    // timer/2 + subtype, so wait/ride
                    // variants inside one 8f bucket at a
                    // fan gate are not pruned as dupes.
                    for idx in 0..128 {
                        if let Some(o) = st.sonic.objects.get(idx) {
                            if o.alive
                                && o.id == 0x5d
                                && (o.x_px() - px).abs() < 288
                                && (o.y_px() - py).abs() < 288
                            {
                                sig ^= ((o.timer / 2) as u8)
                                    .wrapping_mul(67)
                                    ^ (o.extra[0] as u8).wrapping_mul(71)
                                    ^ o.subtype.wrapping_mul(73);
                            }
                        }
                    }
                    // v75: enemy phase signature. Patrol
                    // exact timers (Motobug/Yadrin stop59,
                    // Roller stop120, Bomb fuse143/wait179,
                    // Batbrain hang/swoop, BallHog 15f ball)
                    // mean same player cell at a different
                    // enemy phase has a different future;
                    // without this, wait/bounce variants
                    // were pruned as duplicates (v74 walls).
                    // FNV-style u32 over nearby enemies:
                    // id, routine/routine2, frame, timer/4,
                    // extra[0..4]/4, pos/4, vel sign.
                    let mut esig: u32 = 0x811c9dc5;
                    for idx in 0..128 {
                        if let Some(o) = st.sonic.objects.get(idx) {
                            if o.alive
                                && matches!(o.id, 0x40 | 0x50 | 0x43 | 0x5f | 0x55 | 0x1e | 0x20 | 0x60 | 0x78 | 0x41 | 0x42 | 0x44 | 0x14 | 0x1f | 0x22 | 0x2b | 0x2c | 0x2d | 0x58)
                                && (o.x_px() - px).abs() < 320
                                && (o.y_px() - py).abs() < 320
                            {
                                let vals = [
                                    o.id as u32,
                                    o.routine as u32,
                                    o.routine2 as u32,
                                    o.frame as u32,
                                    (o.timer / 4) as u32,
                                    (o.extra[0] / 4) as u32,
                                    (o.extra[1] / 4) as u32,
                                    (o.extra[2] / 4) as u32,
                                    (o.extra[3] / 4) as u32,
                                    (o.x_px() / 4) as u32,
                                    (o.y_px() / 4) as u32,
                                    o.xvel.signum() as u32,
                                    o.yvel.signum() as u32,
                                    o.subtype as u32,
                                ];
                                for v in vals {
                                    esig ^= v.wrapping_add(0x9e3779b9);
                                    esig = esig.wrapping_mul(0x01000193);
                                    esig ^= esig >> 13;
                                }
                            }
                        }
                    }
                    // hurt/invincible phase also changes
                    // the future at an enemy gate.
                    esig ^= (st.sonic.player.hurt_timer / 8) as u32;
                    esig ^= ((st.sonic.player.invincible_timer / 30) as u32) << 8;
                    // v70: ramp speed/angle variants at
                    // the same cell are not dupes (SLZ
                    // girder layer climb needs gsp).
                    sig ^= ((st.sonic.player.gsp / 512).clamp(-6, 6) as u8)
                        .wrapping_mul(59)
                        ^ (st.sonic.player.angle / 32).wrapping_mul(61);
                    sig ^= (st.sonic.objects.buttons_mask() & 0xff) as u8;
                    sig ^= ((st.sonic.objects.buttons_mask() >> 8) & 0xff) as u8;
                    if st.sonic.player.underwater {
                        sig ^= (st.sonic.player.drown_timer / 60) as u8; // v73 water timing finer
                    }
                    if let Some(stt) = &st.sonic.teleport {
                        sig ^= 0x72u8
                            ^ stt.subtype.wrapping_mul(17)
                            ^ (stt.wp_idx as u8).wrapping_mul(29);
                    }
                    if st.sonic.flow.mode == 5 {
                        if let Some(ss) = &st.sonic.special {
                            sig ^= ss.angle() / 8;
                            sig ^= (ss.rings().min(63) as u8).wrapping_mul(11);
                            if ss.emerald_got() { sig ^= 0x5a; }
                        }
                    }
                    let (kpx, kpy, kvx, kvy) =
                        if st.sonic.flow.mode == 5 {
                            match &st.sonic.special {
                                Some(ss) => {
                                    let (sx, sy) = ss.player_pos();
                                    let (vx, vy) = ss.player_vel();
                                    (sx >> 8, sy >> 8, vx, vy)
                                }
                                None => (px, py, 0, 0),
                            }
                        } else {
                            (px, py, st.sonic.player.xvel,
                             st.sonic.player.yvel)
                        };
                    let key = (
                        kpx.div_euclid(20),
                        kpy.div_euclid(20),
                        st.wp_idx.min(15) as u8,
                        child_flags,
                        (kvx / 512).clamp(-4, 4),
                        (kvy / 512).clamp(-4, 4),
                        ((frames % 128) / 32) as u8,
                        ((sig ^ (st.sonic.flow.mode.wrapping_mul(37))) as u32) << 16 ^ esig,
                    );
                    let c = visited.entry(key).or_insert(0);
                    if *c >= args.plan_visit_cap {
                        continue;
                    }
                    *c += 1;
                }
                let pr = priority_of(
                    &st.sonic, frames, st.wp_idx, st.boss_min_hits,
                    st.ss_entered, st.ss_exited, st.emeralds,
                    st.max_rings, &cell_visits, seed, mi,
                    child_lvl_bounds,
                );
                let cell = (px.div_euclid(96), py.div_euclid(96));
                *cell_visits.entry(cell).or_insert(0) += 1;
                let node = P3Node {
                    parent: nid as i32,
                    macro_idx: mi as i16,
                    seg_len: st.inputs.len() as u16,
                    px,
                    py,
                    rings: st.sonic.player.rings,
                    mode,
                    zone: st.sonic.flow.zone,
                    act: st.sonic.flow.act,
                    lives: st.sonic.flow.lives,
                    sonic: Some(Box::new(st.sonic)),
                    auto: Some(Box::new(st.auto)),
                    frames,
                    best_x: st.best_x,
                    boss_min_hits: st.boss_min_hits,
                    ss_entered: st.ss_entered,
                    ss_exited: st.ss_exited,
                    emeralds: st.emeralds,
                    rings_at_ss: st.rings_at_ss,
                    max_rings: st.max_rings,
                    wp_idx: st.wp_idx,
                    flags: child_flags,
                    lvl_loop: child_lvl_loop,
                    lvl_bounds: child_lvl_bounds,
                    lvl_water: child_lvl_water,
                    lvl_has_water: child_lvl_has_water,
                };
                nodes.push(node);
                let cid = nodes.len() - 1;
                let (dpx, dpy) = match &nodes[cid].sonic {
                    Some(s) => match &s.teleport {
                        Some(stt) => {
                            sonic1::sonic::teleport_destination(stt.subtype)
                        }
                        None => (px, py),
                    },
                    None => (px, py),
                };
                let goal_dist = if mode == 5 { 0 } else {
                    navs[navs.len() - 1].dist_at(dpx, dpy).unwrap_or(4000)
                };
                // Progress by goal-nav distance first:
                // raw best_x/wp_idx rewarded the SLZ3
                // middle spring wall (x2805, waypoints
                // skipped from the wrong route) over the
                // lower route it was meant to follow.
                let wp_dist = if mode == 5 { 0 } else {
                    navs[nodes[cid].wp_idx.min(navs.len() - 1)]
                        .dist_at(dpx, dpy).unwrap_or(4000)
                };
                let ss_prog = if mode == 5 {
                    match &nodes[cid].sonic {
                        Some(s) => match &s.special {
                            Some(ss) => ss.rings() as f64 * 20.0
                                + if ss.emerald_got() { 20000.0 } else { 0.0 }
                                - ss_nav_dist(&ss_nav, s)
                                    .or_else(|| ss_emerald_cell_dist(s))
                                    .unwrap_or(64) as f64 * 300.0,
                            None => 0.0,
                        },
                        None => 0.0,
                    }
                } else { 0.0 };
                // replan-c: boss fight timer/state is
                // progress (LZ chase boss auto-defeats
                // after 2700f; waiting at the capsule
                // must survive as an elite lineage).
                let boss_bonus = match &nodes[cid].sonic {
                    Some(s) => match &s.boss {
                        Some(b) if b.state >= 2 => 20000.0,
                        Some(b) if b.state == 1 => {
                            (b.timer as f64).min(2700.0) * 4.0
                        }
                        _ => 0.0,
                    },
                    None => 0.0,
                };
                let prog_target = if nodes[cid].wp_idx < waypoints.len() {
                    waypoints[nodes[cid].wp_idx]
                } else { nav_goal };
                let prog_euclid = (((prog_target.0 - dpx) as f64).powi(2)
                    + ((prog_target.1 - dpy) as f64).powi(2)).sqrt();
                let progress = ss_prog + nodes[cid].wp_idx as f64 * 6000.0
                    - prog_euclid * 2.0
                    - wp_dist as f64 * 8.0
                    - goal_dist as f64 * 2.0
                    + nodes[cid].best_x as f64 * 0.25
                    + boss_bonus
                    + if nodes[cid].boss_min_hits < 99 {
                        (8 - nodes[cid].boss_min_hits).max(0) as f64 * 4000.0
                    } else { 0.0 }
                    + if nodes[cid].ss_entered { 30000.0 } else { 0.0 }
                    + if nodes[cid].flags & 4 != 0 { 800.0 } else { 0.0 }
                    + if nodes[cid].flags & 8 != 0 { 2500.0 } else { 0.0 }
                    + if nodes[cid].ss_exited { 60000.0 } else { 0.0 }
                    + if nodes[cid].emeralds != 0 { 40000.0 } else { 0.0 }
                    - frames as f64 * 0.02;
                let mut progressed = false;
                if progress > best_progress + 24.0 {
                    progressed = true;
                }
                if goal_dist + 8 < best_goal_dist {
                    best_goal_dist = goal_dist;
                    progressed = true;
                }
                if progress > best_progress {
                    best_progress = progress;
                    best_progress_node = cid;
                }
                if nodes[cid].best_x > nodes[best_x_node].best_x {
                    best_x_node = cid;
                }
                if progressed {
                    last_progress_exp = expansions;
                }
                // Elite archive: diverse near-best states.
                if progress > best_progress - 1500.0 && !done {
                    // replan-b: SS elites keyed on SS pos,
                    // not frozen level coords.
                    let (epx, epy) = if mode == 5 {
                        match &nodes[cid].sonic {
                            Some(s) => match &s.special {
                                Some(ss) => {
                                    let (sx, sy) = ss.player_pos();
                                    (sx >> 8, sy >> 8)
                                }
                                None => (px, py),
                            },
                            None => (px, py),
                        }
                    } else { (px, py) };
                    let ecell = (epx.div_euclid(192), epy.div_euclid(192));
                    let mut dominated = false;
                    for e in elites.iter_mut() {
                        let en = &nodes[e.node];
                        if (en.px.div_euclid(192), en.py.div_euclid(192)) == ecell
                            && en.wp_idx == nodes[cid].wp_idx
                        {
                            if progress > e.progress {
                                e.node = cid;
                                e.progress = progress;
                                if let (Some(s), Some(a)) =
                                    (&nodes[cid].sonic, &nodes[cid].auto)
                                {
                                    e.sonic = (**s).clone();
                                    e.auto = (**a).clone();
                                }
                                e.lvl_loop = nodes[cid].lvl_loop.clone();
                                e.lvl_bounds = nodes[cid].lvl_bounds;
                                e.lvl_water = nodes[cid].lvl_water;
                                e.lvl_has_water = nodes[cid].lvl_has_water;
                            }
                            dominated = true;
                            break;
                        }
                    }
                    if !dominated {
                        if let (Some(s), Some(a)) =
                            (&nodes[cid].sonic, &nodes[cid].auto)
                        {
                            elites.push(P5Elite {
                                node: cid,
                                progress,
                                sonic: (**s).clone(),
                                auto: (**a).clone(),
                                lvl_loop: nodes[cid].lvl_loop.clone(),
                                lvl_bounds: nodes[cid].lvl_bounds,
                                lvl_water: nodes[cid].lvl_water,
                                lvl_has_water: nodes[cid].lvl_has_water,
                            });
                        }
                        if elites.len() > 64 {
                            // Keep root + best 63.
                            let mut tail: Vec<P5Elite> = elites.drain(1..).collect();
                            tail.sort_by(|a, b| {
                                b.progress.partial_cmp(&a.progress)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            });
                            tail.truncate(63);
                            elites.extend(tail);
                        }
                    }
                }
                if done {
                    completed_node = Some(cid);
                    break;
                }
                frontier.push((pr, cid));
            }
            drop(parent_sonic);
            drop(parent_auto);
            if completed_node.is_some() {
                break;
            }
            if t0.elapsed().as_secs() > args.plan_wall {
                break;
            }
        }
        if completed_node.is_some() {
            break;
        }
        // Frontier prune with reserves.
        if frontier.len() > frontier_cap {
            frontier.sort_by(|a, b| {
                a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)
            });
            let keep = frontier_cap * 2 / 3;
            let mut in_keep: std::collections::HashSet<usize> =
                std::collections::HashSet::new();
            let mut kept: Vec<(f64, usize)> = Vec::new();
            let take = |pr: f64, id: usize,
                            kept: &mut Vec<(f64, usize)>,
                            in_keep: &mut std::collections::HashSet<usize>| {
                if kept.len() < keep && in_keep.insert(id) {
                    kept.push((pr, id));
                }
            };
            for &(pr, id) in frontier.iter().take(keep / 2) {
                take(pr, id, &mut kept, &mut in_keep);
            }
            // Route-band reserve: best per (y-band, wp).
            let mut bands: std::collections::HashMap<(i32, usize), (f64, usize)> =
                std::collections::HashMap::new();
            for &(pr, id) in &frontier {
                let key = (nodes[id].py.div_euclid(192), nodes[id].wp_idx);
                let e = bands.entry(key).or_insert((pr, id));
                if pr < e.0 {
                    *e = (pr, id);
                }
            }
            let mut band_best: Vec<(f64, usize)> = bands.into_values().collect();
            band_best.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            for (pr, id) in band_best {
                if kept.len() >= keep * 5 / 8 {
                    break;
                }
                take(pr, id, &mut kept, &mut in_keep);
            }
            for &(pr, id) in &frontier {
                if kept.len() >= keep * 3 / 4 {
                    break;
                }
                if nodes[id].flags & 1 == 0 {
                    take(pr, id, &mut kept, &mut in_keep);
                }
            }
            for &(pr, id) in &frontier {
                if kept.len() >= keep * 17 / 20 {
                    break;
                }
                if nodes[id].flags & 4 != 0 {
                    take(pr, id, &mut kept, &mut in_keep);
                }
            }
            let mut by_x: Vec<(f64, usize)> = frontier.clone();
            by_x.sort_by_key(|&(_, id)| {
                std::cmp::Reverse(
                    nodes[id].wp_idx as i64 * 20000 + nodes[id].best_x as i64
                        + if nodes[id].boss_min_hits < 99 {
                            (8 - nodes[id].boss_min_hits).max(0) as i64 * 4000
                        } else { 0 },
                )
            });
            for (pr, id) in by_x {
                if kept.len() >= keep * 9 / 10 {
                    break;
                }
                take(pr, id, &mut kept, &mut in_keep);
            }
            let mut by_novel: Vec<(u32, f64, usize)> = frontier
                .iter()
                .map(|&(pr, id)| {
                    let cell = (nodes[id].px.div_euclid(96), nodes[id].py.div_euclid(96));
                    (cell_visits.get(&cell).copied().unwrap_or(0), pr, id)
                })
                .collect();
            by_novel.sort_by(|a, b| a.0.cmp(&b.0));
            for (_, pr, id) in by_novel {
                if kept.len() >= keep {
                    break;
                }
                take(pr, id, &mut kept, &mut in_keep);
            }
            for &(pr, id) in &frontier {
                if kept.len() >= keep {
                    break;
                }
                take(pr, id, &mut kept, &mut in_keep);
            }
            for &(_, id) in &frontier {
                if !in_keep.contains(&id) {
                    nodes[id].sonic = None;
                    nodes[id].auto = None;
                }
            }
            frontier = kept;
        }
        if expansions % 5120 < batch as u64 {
            let b = &nodes[best_progress_node];
            println!(
                "planner5: epoch {} expansions {} generated {} frontier {} elites {} best player ({},{}) best_x {} frames {} boss_min {} rings {} goal_dist {} wall_s {:.1}",
                epoch, expansions, generated, frontier.len(), elites.len(),
                b.px, b.py, b.best_x, b.frames, b.boss_min_hits, b.rings,
                best_goal_dist, t0.elapsed().as_secs_f64()
            );
        }
    }

    let (final_id, completed) = match completed_node {
        Some(id) => (id, true),
        None => {
            if nodes[best_x_node].best_x
                > nodes[best_progress_node].best_x + 128
            {
                println!(
                    "planner5: recording furthest-x node player ({},{}) best_x {} over nav-best ({},{}) best_x {}",
                    nodes[best_x_node].px, nodes[best_x_node].py,
                    nodes[best_x_node].best_x,
                    nodes[best_progress_node].px,
                    nodes[best_progress_node].py,
                    nodes[best_progress_node].best_x
                );
                (best_x_node, false)
            } else {
                (best_progress_node, false)
            }
        }
    };
    for e in elites.iter() {
        let en = &nodes[e.node];
        println!(
            "planner5: elite player ({},{}) best_x {} wp {} frames {} progress {:.0}",
            en.px, en.py, en.best_x, en.wp_idx, en.frames, e.progress
        );
    }
    // v12 dev: preserve every elite as its own record
    // ({record}.eliteN.rle) so upper-line elites are not
    // lost when the furthest-x node is a low trap.
    if let Some(path) = &args.record {
        for (ei, e) in elites.iter().enumerate() {
            let mut echain: Vec<usize> = Vec::new();
            let mut ecur = e.node as i32;
            while ecur >= 0 {
                echain.push(ecur as usize);
                ecur = nodes[ecur as usize].parent;
            }
            echain.reverse();
            let mut einputs: Vec<u8> = if prefix_inputs.is_empty() {
                pre.clone()
            } else {
                prefix_inputs.clone()
            };
            let mut st = RollState {
                sonic: root_template_sonic.clone(),
                auto: root_template_auto.clone(),
                inputs: Vec::new(),
                deaths: 0,
                best_x: spawn_x,
                boss_min_hits: 99,
                ss_entered: false,
                ss_exited: false,
                emeralds: 0,
                rings_at_ss: 0,
                max_rings: 0,
                path: Vec::new(),
                wp_idx: 0,
                waypoints: waypoints.clone(),
            };
            st.sonic.rom = rom.clone();
            st.sonic.level = pristine_level.clone();
            if let Some(l) = &mut st.sonic.level {
                l.loop_swapped = nodes[0].lvl_loop.clone();
                l.boundary_left = nodes[0].lvl_bounds[0];
                l.boundary_right = nodes[0].lvl_bounds[1];
                l.boundary_top = nodes[0].lvl_bounds[2];
                l.boundary_bottom = nodes[0].lvl_bounds[3];
                l.water_level = nodes[0].lvl_water;
                l.has_water = nodes[0].lvl_has_water;
            }
            for id in echain.iter().skip(1) {
                let node = &nodes[*id];
                if node.macro_idx < 0 {
                    continue;
                }
                let (kind, param, dir_bit) = macros[node.macro_idx as usize];
                st.inputs.clear();
                apply_macro(&mut st, kind, param, dir_bit, node.seg_len as u32);
                einputs.extend_from_slice(&st.inputs);
            }
            let epath = format!("{path}.elite{ei}.rle");
            let _ = std::fs::write(&epath, format_rle(&einputs));
            println!(
                "planner5: elite{ei} recorded {} frames player ({},{}) to {epath}",
                einputs.len(), st.sonic.player.x_px(), st.sonic.player.y_px()
            );
        }
    }
    let mut chain: Vec<usize> = Vec::new();
    let mut cur = final_id as i32;
    while cur >= 0 {
        chain.push(cur as usize);
        cur = nodes[cur as usize].parent;
    }
    chain.reverse();
    let mut inputs: Vec<u8> = if prefix_inputs.is_empty() {
        pre.clone()
    } else {
        prefix_inputs.clone()
    };
    {
        let mut st = RollState {
            sonic: root_template_sonic,
            auto: root_template_auto,
            inputs: Vec::new(),
            deaths: 0,
            best_x: spawn_x,
            boss_min_hits: 99,
            ss_entered: false,
            ss_exited: false,
            emeralds: 0,
            rings_at_ss: 0,
            max_rings: 0,
            path: Vec::new(),
            wp_idx: 0,
            waypoints: waypoints.clone(),
        };
        st.sonic.rom = std::mem::take(&mut rom);
        st.sonic.level = shared_level.take().or_else(|| pristine_level.clone());
        if let Some(l) = &mut st.sonic.level {
            l.loop_swapped = nodes[0].lvl_loop.clone();
            l.boundary_left = nodes[0].lvl_bounds[0];
            l.boundary_right = nodes[0].lvl_bounds[1];
            l.boundary_top = nodes[0].lvl_bounds[2];
            l.boundary_bottom = nodes[0].lvl_bounds[3];
            l.water_level = nodes[0].lvl_water;
            l.has_water = nodes[0].lvl_has_water;
        }
        for id in chain.iter().skip(1) {
            let node = &nodes[*id];
            if node.macro_idx < 0 {
                continue; // restart clone
            }
            let (kind, param, dir_bit) = macros[node.macro_idx as usize];
            st.inputs.clear();
            apply_macro(&mut st, kind, param, dir_bit, node.seg_len as u32);
            inputs.extend_from_slice(&st.inputs);
        }
        let fnode = &nodes[final_id];
        if st.sonic.player.x_px() != fnode.px || st.sonic.player.y_px() != fnode.py {
            println!(
                "planner5: WARNING reconstruction end ({},{}) != node ({},{})",
                st.sonic.player.x_px(), st.sonic.player.y_px(), fnode.px, fnode.py
            );
        }
    }
    let f = &nodes[final_id];
    println!(
        "planner5: {} frames {} deaths 0 best_x {} boss_min_hits {} ss_entered {} ss_exited {} rings_at_ss {} emeralds {:06b} max_rings {} mode {} zone {} act {} player ({},{}) rings {} lives {} expansions {} generated {} epochs {} wall_s {:.1}",
        if completed { "COMPLETED" } else { "FAILED" },
        inputs.len(), f.best_x, f.boss_min_hits,
        f.ss_entered as u8, f.ss_exited as u8, f.rings_at_ss,
        f.emeralds, f.max_rings, f.mode, f.zone, f.act,
        f.px, f.py, f.rings, f.lives,
        expansions, generated, epoch, t0.elapsed().as_secs_f64()
    );
    if let Some(path) = &args.record {
        let _ = std::fs::write(path, format_rle(&inputs));
        println!("planner5: recorded {} frames to {path}", inputs.len());
    }
}

}
#[cfg(feature = "dev-tools")]
use planner::{run_planner, run_planner2, run_planner3, run_planner4, run_planner5};
#[cfg(not(feature = "dev-tools"))]
fn run_planner(_args: &Args, _sonic: Sonic) {
    eprintln!("sonic-dev: planner requires --features dev-tools");
}
#[cfg(not(feature = "dev-tools"))]
fn run_planner2(_args: &Args, _sonic: Sonic) {
    eprintln!("sonic-dev: planner requires --features dev-tools");
}
#[cfg(not(feature = "dev-tools"))]
fn run_planner3(_args: &Args, _sonic: Sonic) {
    eprintln!("sonic-dev: planner requires --features dev-tools");
}
#[cfg(not(feature = "dev-tools"))]
fn run_planner4(_args: &Args, _sonic: Sonic) {
    eprintln!("sonic-dev: planner requires --features dev-tools");
}
#[cfg(not(feature = "dev-tools"))]
fn run_planner5(_args: &Args, _sonic: Sonic) {
    eprintln!("sonic-dev: planner requires --features dev-tools");
}

#[cfg(test)]
mod autopilot_tests {
    use super::{format_rle, parse_rle};

    #[test]
    fn rle_roundtrip() {
        let seq = vec![0u8, 0, 8, 8, 8, 40, 8, 0];
        assert_eq!(parse_rle(&format_rle(&seq)), seq);
        assert_eq!(format_rle(&[8, 8, 0]), "8:2,0:1");
    }
}
