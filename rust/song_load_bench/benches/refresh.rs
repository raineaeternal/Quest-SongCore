//! Every scenario with every version. The levels are in `TMPDIR`, which can be on another disk.
//! `BENCH_LEVELS` is how many, and `BENCH_LABEL` names the results.

use std::env;
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use song_load_bench::fixture::Fixture;
use song_load_bench::scenario::{Runner, Scenario};
use song_load_bench::{Async, Loader, Original, Raine};

/// As in the mod, in every version.
const THREADS: usize = 8;

fn bench<L: Loader>(c: &mut Criterion, name: &str, fixture: &Fixture, threads: usize) {
    let label = env::var("BENCH_LABEL").unwrap_or_else(|_| "fast".into());
    for scenario in Scenario::ALL {
        let mut runner = Runner::<L>::new(scenario, fixture, threads);
        // Not all versions can do every scenario.
        if runner.run().is_none() {
            continue;
        }
        let mut group = c.benchmark_group(format!("{label}/{}", scenario.name()));
        group.bench_function(BenchmarkId::from_parameter(name), |b| {
            b.iter_custom(|times| {
                (0..times).map(|_| runner.run().expect("it ran before")).sum()
            });
        });
        group.finish();
    }
}

fn refresh(c: &mut Criterion) {
    let levels = env::var("BENCH_LEVELS").map_or(500, |levels| levels.parse().expect("a number"));
    let fixture = Fixture::new(levels).expect("the disk has room");
    bench::<Original>(c, "original", &fixture, THREADS);
    bench::<Raine>(c, "raine", &fixture, THREADS);
    bench::<Async>(c, "async", &fixture, THREADS);
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(15)
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(1));
    targets = refresh
}
criterion_main!(benches);
