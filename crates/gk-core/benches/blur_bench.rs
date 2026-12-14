use criterion::{black_box, criterion_group, criterion_main, Criterion};
use gk_core::blur::snapshot_blur_to_bmp;

fn bench_snapshot_blur_800x200(c: &mut Criterion) {
    let width = 800u32;
    let height = 200u32;
    let mut src = vec![0u8; (width * height * 4) as usize];
    for (i, chunk) in src.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        chunk[0] = (i % 256) as u8;
        chunk[1] = ((i / 3) % 256) as u8;
        chunk[2] = ((i / 7) % 256) as u8;
        chunk[3] = 255;
    }

    c.bench_function("snapshot_blur_800x200_to_bmp", |b| {
        b.iter(|| black_box(snapshot_blur_to_bmp(black_box(&src), width, height)));
    });
}

criterion_group!(benches, bench_snapshot_blur_800x200);
criterion_main!(benches);
