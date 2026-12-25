//! Runs one scenario once, for `requests.py` to count its file requests with strace.

use std::env;

use song_load_bench::fixture::Fixture;
use song_load_bench::scenario::{Runner, Scenario};
use song_load_bench::{Async, Loader, Original, Raine};

fn run<L: Loader>(scenario: Scenario, fixture: &Fixture) {
    if Runner::<L>::new(scenario, fixture, 8).run().is_none() {
        println!("unsupported");
    }
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let [version, scenario, levels] = &args[..] else {
        panic!("usage: requests <version> <scenario> <levels>");
    };
    let scenario = Scenario::ALL.into_iter().find(|known| known.name() == scenario);
    let scenario = scenario.expect("a known scenario");
    let fixture = Fixture::new(levels.parse().expect("a number")).expect("the disk has room");
    match version.as_str() {
        "original" => run::<Original>(scenario, &fixture),
        "raine" => run::<Raine>(scenario, &fixture),
        "async" => run::<Async>(scenario, &fixture),
        _ => panic!("no such version"),
    }
}
