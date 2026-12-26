# Observations storage benchmark

This benchmark supplies proxy measurements for [#612](https://github.com/prism3d-app/prism3d/issues/612)
and [ADR 0013](../adr/0013-sampled-readings.md). It does not install a backend,
run a workshop, read credentials, or connect to a printer or Home Assistant.
The workloads are **generated approximations**, not captures from equipment.

## Reproduce

Run from the repository root with the repository's Rust toolchain. Put `TMPDIR`
on the storage under test; SQLite and archive files go in private temporary
directories there and are deleted normally. Allow at least 1 GiB of free space
beyond the Cargo build. On macOS, `/usr/bin/time -l` reports maximum resident
set size in bytes; use `/usr/bin/time -v` on Linux (KiB).

```sh
cargo build --locked --release -p observations-bench
mkdir -p target/observations-evidence
/usr/bin/time -l target/release/observations-bench sqlite \
    > target/observations-evidence/sqlite.csv 2> target/observations-evidence/sqlite.time
/usr/bin/time -l target/release/observations-bench archive \
    > target/observations-evidence/archive.csv 2> target/observations-evidence/archive.time
/usr/bin/time -l target/release/observations-bench archive-recovery \
    > target/observations-evidence/archive-recovery.csv 2> target/observations-evidence/archive-recovery.time
cargo test --locked -p observations-bench
cargo fmt --check -p observations-bench
cargo clippy --locked -p observations-bench --all-targets -- -D warnings
```

Each record starts with its metric name, with a `columns` record spelling out
its fields. `graph_check` means all three SQLite layouts produced equal chart rows for
every probe (including count, valid count, integer sum, and extrema). The
binary exits nonzero on mismatches, unexpected recovery, or invalid archives.
Pass `idle`, `long-print`, `fleet`, or `dryer-outage` after a command to
limit a graph or archive replay to one workload. Archives are available only
for long print and dryer/outage.

For peak RSS by layout, start a fresh process per workload and layout, e.g.:

```sh
/usr/bin/time -l target/release/observations-bench sqlite fleet samples
/usr/bin/time -l target/release/observations-bench sqlite fleet buckets-60s
/usr/bin/time -l target/release/observations-bench sqlite fleet tiered-24h
```

These isolated runs omit the other layouts and the recovery subprocesses.
They report process RSS (including generated rows, caches and chart results),
not just SQLite allocations. Run `sqlite` without a layout for comparisons and
the two small WAL recovery fixtures.

### Separate disposable PostgreSQL replay

This optional run requires the pinned PostgreSQL 17 Alpine image in the
**local** Docker daemon. An absent image makes `--pull=never` fail; explicitly
pull that public image beforehand if needed. Do not use a workshop database,
Docker network, or remote Docker daemon. The command below uses a fresh
container with no network, published ports, or host mounts. PostgreSQL listens
only on a private Unix socket inside the container and `--rm` discards its data.

```sh
target/release/observations-bench postgres-sql > target/observations-evidence/postgres.sql
docker --host unix:///var/run/docker.sock run --pull=never --rm -i --network none \
    --user postgres --entrypoint sh \
    postgres@sha256:69bacad2d537e24ac7f3e54cf875c3f0c2e8a985a40db3f63d27ab777748cd67 -ec '
        scratch=$(mktemp -d /var/lib/postgresql/data/observations.XXXXXX)
        initdb -D "$scratch/db" --no-locale -A trust >&2
        pg_ctl -D "$scratch/db" -l "$scratch/server.log" -w start \
            -o "-c listen_addresses= -c unix_socket_directories=$scratch -c autovacuum=off" >&2
        trap "pg_ctl -D \"$scratch/db\" -m fast -w stop >&2" EXIT
        psql -X --csv -t -h "$scratch" -d postgres
    ' < target/observations-evidence/postgres.sql > target/observations-evidence/postgres.csv
```

## Generated workloads and semantics

Each graph replay covers eight simulated days with half-open time bounds.
Identifiers are deterministic from workload, source generation, device, and
channel; time is elapsed integer seconds from a synthetic origin. The generator
uses fixed formulas without random seeds or external assets. Values are scaled
integers (e.g. hundredths of a degree for a temperature); targets are separate
channels. An explicitly unavailable reading is null, and nothing is synthesized
for missed intervals. There is no model of real report jitter, out-of-order
arrival, reconnect bursts, or heterogeneous source capabilities.

| Workload | Sources and schedule |
| --- | --- |
| Idle | One printer, four channels (nozzle, bed, and the two targets), every 60 s. A value that is really zero stays numeric zero. |
| Long print | One printer, eight channels (the four above, chamber, two fans, and progress), 30 h at 2 s and otherwise at 60 s. Warm-up, changing fans, measured/target separation, and a 4-minute gap with an explicit unavailable marker halfway through the print. |
| Busy fleet | 24 printers × eight channels, staggered by one hour; each prints 6 h/day at 10 s and is otherwise sampled every 120 s. All feed the same graph database. |
| Dryer/outage | One generated meter, watts and a separate cumulative-energy register. Every 120 s until the last 8 h, then every 15 s; includes a brief spike, sustained cyclic heat, a 38-minute gap with an explicit unavailable marker and reconnect, and a sustained return to standby. This is a [#495](https://github.com/prism3d-app/prism3d/issues/495)-shaped input, not a detector implementation. |

## What is measured

**SQLite graph.** One fresh WAL database per trial variant, not one per device or
consumer. All graph tables use a `WITHOUT ROWID` primary key `(series, t)` and a
separate time index for pruning. Indexed samples store nullable values;
buckets fold each sealed minute, losing temporal detail but not
received/valid counts, sum, or extrema. They cannot answer arbitrary
partial-minute queries or recover the order of readings. Compare aligned
six-hour graphs at five minutes per point and seven-day graphs at one hour
per point, all channels of the first device. Empty bins stay absent. Counts
are not a complete description of where a gap lies within a bin.

**SQLite tier transition.** `tiered-24h` writes raw samples first. Each hourly
commit also revisits the hour aging past 24 h. Within each series, a minute
with more than one sample and no explicit unavailable marker moves to a second
table of summaries. Singletons and minutes with unavailable readings stay raw.
The insert and delete share the writer transaction. A single reader statement
combines counts, sums and extrema across both tables, not averages of averages.
Raw samples count when their timestamps fall within the requested range.
A summary counts only if the range includes its entire minute. These generated
runs use aligned windows and ordered writes; they do not establish gap detection
for arbitrary inputs, late arrivals or partial permission intervals.

One synthetic hour is committed per transaction, replayed as fast as possible.
The write timer includes bucket folding, SQL work, commit, and automatic WAL
checkpoints, not waveform generation. SQLite uses `synchronous=FULL`, a
1,000-page automatic checkpoint target, and an 8 MiB page-cache budget per
connection. A separate reader is cued at each final-day hour boundary, while
the writer advances. The cue excludes the new hour from the chart bounds.
The reader alternates which range it queries first, and the CSV marks queries
whose measured wall-clock interval actually overlapped a timed write batch.
The channel holds no backlog; the writer waits at a cue if the reader is late.
File lengths for DB/WAL/SHM are sampled after each commit, reporting the trio
at the largest observed total (not cumulative writes, allocated blocks, or an
in-transaction peak). Pruning deletes the oldest day in 24 hourly transactions.
`sqlite_maintenance` gives the two explicit truncate checkpoint times outside
the prune timer, plus the raw rows replaced, summaries created and time inside
the compaction statements. Compaction is **included** in `write_ms`; its own
timer excludes commit. `stored` counts physical rows across both tables before
pruning. No `VACUUM`: free pages can be reused, not returned to the filesystem
by this benchmark.

**SQLite recovery.** On a small separate DB for each uniform layout, a child process
commits a dryer reading and outage to the graph and to a separate ordered input
table, then exits after inserting but before committing reconnect. The parent
reopens the WAL and checks committed graph coverage, rollback, and catch-up
after a known cursor. It then redelivers reconnect, removes graph history
without touching inputs, and checks that an expired cursor yields a gap.
The timing is reopen plus first chart and input read, not detector recovery,
an OS crash, power-loss durability, or recovery of a fleet-sized WAL.

**Archives.** Compare newline-delimited JSON and fixed-width little-endian
records (16 bytes: seconds, series ID, value or reserved null marker). Both use
gzip level 6 with 10-minute or 60-minute independently decodable files and a
JSON manifest containing time intervals, source/channel identity and units.
The test saves the 30-hour print and the dryer's final eight hours, encodes,
syncs each file and the manifest, reopens the manifest, and reads a ten-minute
range (crossing a 10-minute boundary). It compares the full decode record for
record, then truncates a middle gzip frame and checks that it is rejected and
that the next frame still reads exactly. This is a fresh-open read with OS
page cache left alone, not cold media. The separate `archive-recovery` run
tests [manifest publication](#archive-publication-after-writer-exit).

**PostgreSQL.** Same source and graph summaries, ordinary indexed heap tables,
one `COPY`/commit per synthetic hour, matching one-day pruning, and one read per
range after ingest. Report table plus index size and WAL insert-position change,
not peak physical disk. With the rows and 60-second aggregates prepared
beforehand, PostgreSQL copy time includes SQL, durability and the psql feed but
not generator or compaction time; its reads materialize in temporary tables.
There is no concurrent load or restart test in this replay. Compare layouts
*within* each engine, not wall times between engines.

## Proxy results: 2026-12-22

One run per variant, in order, with the commands above. This was an Apple M5 Pro
(18 logical CPUs, 48 GiB RAM, arm64), macOS 27.0.1, local APFS on an internal
Apple AP1024Z SSD. Rust 1.99.1 (`58cf8f9c3`) used the locked `rusqlite` 0.43.0
(bundled SQLite 3.54.1) and `flate2` 1.1.11 (`miniz_oxide` 0.9.1). PostgreSQL
17.12 ran separately on the same host in OrbStack's Linux arm64 VM (Docker
29.8.2, Btrfs-backed VM volume, `fsync` and `synchronous_commit` on).
**Neither is a representative workshop ARM/storage measurement**: no
low-power target, SD/eMMC, or deployment-class SSD was measured. No real traces
were available for this slice.

Values separated by `/` below are **indexed samples / 60-second buckets**.
MiB are binary units. CSV and process metrics from the local run are in
`target/observations-evidence/`; rerunning produces new files there.

### SQLite

| Workload | Source rows | Stored rows | DB after checkpoint (MiB) | Peak observed DB+WAL+SHM (MiB) | Write total (ms) | Oldest day prune total (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Idle | 46,080 | 46,080 / 46,080 | 1.055 / 1.352 | 6.320 / 5.129 | 72.2 / 51.8 | 4.5 / 4.7 |
| Long print | 508,808 | 508,808 / 92,136 | 12.078 / 2.777 | 25.524 / 7.520 | 424.6 / 99.3 | 7.1 / 7.6 |
| Fleet | 4,147,200 | 4,147,200 / 1,382,400 | 102.645 / 44.680 | 172.590 / 108.937 | 3,786.4 / 1,859.0 | 306.4 / 133.2 |
| Dryer/outage | 14,578 | 14,578 / 11,926 | 0.336 / 0.371 | 4.175 / 4.191 | 22.1 / 22.0 | 2.5 / 2.8 |

All 384 chart probes returned identical chart data across paired layouts.
This table includes only probes that actually overlapped a timed write batch
(12–24 per cell). The nearest-rank p95s describe this run, not a latency SLO.

| Workload | 6 h p50 (ms) | 6 h p95 (ms) | 7 d p50 (ms) | 7 d p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| Idle | 0.409 / 0.449 | 0.773 / 0.545 | 6.276 / 7.010 | 8.626 / 7.350 |
| Long print | 16.595 / 0.852 | 20.113 / 0.903 | 58.157 / 14.244 | 74.304 / 14.657 |
| Fleet | 0.678 / 0.465 | 4.714 / 0.685 | 30.204 / 13.294 | 33.162 / 14.640 |
| Dryer/outage | 0.137 / 0.155 | 0.561 / 0.273 | 1.447 / 1.766 | 1.944 / 1.843 |

- SQLite peak process RSS was 54,788,096 bytes (52.2 MiB), including generated
  batches, caches and saved chart comparisons, not a per-layout allocation
  measurement. Wall time for the whole SQLite run was 9.43 s. The fleet WAL at
  peak observed total occupied 70.4 / 64.3 MiB; a limit based only on the
  checkpointed DB would miss this. Pruning freed reusable pages without shrinking
  the files; for the fleet, 3,112 / 1,332 pages were on the freelist.
- Child-process WAL recovery and first read took 0.481 / 0.478 ms in the small
  dryer fixture. Both layouts kept the committed reading and outage, excluded
  the uncommitted reconnect and reported a gap for the expired input cursor
  after graph deletion and input expiry. This does not size a production log
  or establish detector exactly-once behavior.

### PostgreSQL (separate replay)

The two layouts' chart results matched for both ranges on all four workloads.
Single reads below are not SQLite-style concurrent latencies. No server RSS
was captured.

| Workload | Heap+indexes (MiB) | Copy total (ms) | Prune total (ms) | 6 h read (ms) | 7 d read (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle | 4.305 / 5.008 | 338.0 / 449.6 | 33.7 / 28.0 | 2.566 / 2.685 | 10.357 / 11.261 |
| Long print | 45.570 / 9.719 | 729.1 / 268.0 | 28.3 / 19.7 | 11.817 / 2.299 | 92.558 / 19.841 |
| Fleet | 360.992 / 154.062 | 5,148.1 / 2,061.3 | 195.0 / 57.9 | 2.747 / 2.578 | 226.806 / 38.547 |
| Dryer/outage | 1.508 / 1.438 | 279.5 / 380.4 | 53.0 / 25.9 | 2.079 / 107.473 | 3.677 / 7.996 |

The fleet emitted 675.3 / 264.1 MiB of WAL during copy. Sparse timings,
including the single 107 ms bucket read on the dryer, are not stable
rankings. The replay does not account for vacuum or steady-state churn.

### Archive

All eight variants round-tripped available and unavailable observations with
exact times and values, refused the truncated middle file, and recovered the
following intact file. Reported archive and selective-read bytes include the
manifest, but exclude filesystem allocation and per-object overhead.
Whole-process peak RSS was 26,738,688 bytes (25.5 MiB) for the archive run.

| Session (rows) | Encoding | Chunk (min) | Total bytes | Encode + sync (ms) | Full decode (ms) | Select/reopen (ms) | Select bytes (chunks) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Print (431,048) | JSONL/gzip | 10 | 1,295,017 | 981.7 | 46.9 | 0.936 | 26,156 (2) |
| Print | JSONL/gzip | 60 | 1,273,272 | 275.9 | 31.2 | 1.300 | 46,727 (1) |
| Print | fixed16/gzip | 10 | 1,328,938 | 1,010.4 | 25.9 | 0.642 | 25,375 (2) |
| Print | fixed16/gzip | 60 | 1,280,982 | 297.9 | 9.5 | 0.413 | 46,080 (1) |
| Dryer (3,538) | JSONL/gzip | 10 | 18,175 | 197.4 | 3.2 | 0.287 | 2,944 (2) |
| Dryer | JSONL/gzip | 60 | 12,675 | 36.8 | 0.9 | 0.217 | 1,430 (1) |
| Dryer | fixed16/gzip | 10 | 15,330 | 199.8 | 3.7 | 0.320 | 2,912 (2) |
| Dryer | fixed16/gzip | 60 | 10,961 | 36.0 | 0.8 | 0.191 | 1,334 (1) |

## SQLite tier comparison: 2026-12-26

One `sqlite` run on the Apple M5 Pro proxy described above (macOS 27.0.1,
local APFS, Rust 1.99.1, SQLite 3.54.1). The same eight days of generated input
went through all three layouts for each workload, in the order shown. Each of
the 192 aligned chart requests returned identical rows in all three layouts
(576 reads). The timed reads below are nearest-rank p95 for only the 12–24
probes per cell that overlapped a write. The fleet stores 24 devices but charts
one. RSS comes from a **separate** isolated process per row.

| Workload | Layout | DB before prune (MiB) | Peak DB+WAL+SHM (MiB) | Peak RSS (MiB) | Write (ms) | Prune (ms) | 6 h p95 (ms) | 7 d p95 (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Idle | Samples | 1.055 | 6.320 | 9.36 | 60.2 | 4.7 | 0.81 | 8.24 |
| Idle | Buckets | 1.352 | 5.129 | 10.58 | 63.7 | 5.4 | 0.90 | 8.43 |
| Idle | Tiered | 1.063 | 6.327 | 9.86 | 80.2 | 5.1 | 1.55 | 9.94 |
| Long print | Samples | 12.078 | 25.524 | 41.44 | 468.7 | 7.5 | 27.20 | 81.79 |
| Long print | Buckets | 2.777 | 7.520 | 16.33 | 107.2 | 8.1 | 1.06 | 15.90 |
| Long print | Tiered | 10.477 | 27.199 | 43.73 | 682.7 | 7.6 | 33.20 | 105.25 |
| Fleet | Samples | 102.645 | 172.590 | 25.31 | 4,395.6 | 333.0 | 10.24 | 49.61 |
| Fleet | Buckets | 44.680 | 108.937 | 22.28 | 2,049.3 | 135.3 | 0.65 | 13.89 |
| Fleet | Tiered | 60.422 | 68.461 | 23.48 | 9,759.1 | 124.9 | 7.12 | 28.86 |
| Dryer/outage | Samples | 0.336 | 4.175 | 6.14 | 22.1 | 2.5 | 0.56 | 2.00 |
| Dryer/outage | Buckets | 0.371 | 4.191 | 6.41 | 22.0 | 2.5 | 0.25 | 1.92 |
| Dryer/outage | Tiered | 0.344 | 4.199 | 6.48 | 27.5 | 2.7 | 0.72 | 2.64 |

- The fleet moved 2,903,040 readings into 483,840 minute summaries. The
  checkpointed DB was 41% smaller than raw, but ingest took 2.22 times as
  long, including 4,776 ms compacting old data. Explicit truncate checkpoints
  before/after pruning took 11.11/0.15 ms for raw, 4.74/4.09 ms for buckets
  and 0.23/0.15 ms for tiered. WAL size and checkpoint cost depend on reader
  scheduling and automatic checkpoints. Do not budget from one observed peak.
- Only the first eight hours of the 30-hour print aged out of the raw tier
  (115,200 readings → 3,840 summaries, 231 ms compacting). The database shrank
  by 13% versus raw, yet peak disk and both read p95s were higher. The read
  comparison includes the cost of combining two tables even for recent data.
- No minute qualified in idle or dryer/outage: sparse standby rows stayed
  raw and the whole active dryer session was recent. Scanning the aging hours
  still cost 22.5 and 5.6 ms respectively. A separate test covers an older
  minute with both a reading and an explicit outage, rollback, partial windows
  and pruning. The small recovery probes still cover only the uniform layouts.

## Archive publication after writer exit

On 2026-12-26, `archive-recovery` ran each combination once on a local Apple
M5 Pro proxy (macOS 27.0.1, APFS, Rust 1.99.1, `flate2` 1.1.11). For each
trial a new child writes and syncs **all** chunks in a fresh directory, then
exits without Rust cleanup at one of three points:

- **Torn:** write and sync just the first half of `index.pending` to model
  a short manifest. This is a deliberate byte cut, not a torn sector.
- **Staged:** write and sync the complete `index.pending`.
- **Published:** rename that complete file to `index.json` in the same directory.

The parent checks the exit code, file names and exact manifest bytes. Only
`index.json` counts as published. The parent parses it and reads the full
range. Before publication, the parent can still audit the chunks using the
**known fixture** (session, series, encoding, intervals and file names), not
by inferring a complete session from a directory listing. `verify_ms` includes
rebuilding the expected index from the fixture and file lengths, checking the
manifest, decoding all frames and comparing every row to the generated input.
It excludes generation, process startup and writing. Bytes are logical lengths
of all chunks plus the manifest as found, not allocated disk space.

| Session | Encoding | Chunk (min) | Torn bytes | Staged = published bytes | Verify ms (torn / staged / published) |
| --- | --- | ---: | ---: | ---: | ---: |
| Print | JSONL/gzip | 10 | 1,289,798 | 1,295,017 | 77.201 / 74.932 / 72.894 |
| Print | JSONL/gzip | 60 | 1,272,013 | 1,273,272 | 35.688 / 31.557 / 31.577 |
| Print | fixed16/gzip | 10 | 1,323,720 | 1,328,938 | 41.607 / 45.105 / 26.982 |
| Print | fixed16/gzip | 60 | 1,279,724 | 1,280,982 | 10.760 / 10.563 / 9.956 |
| Dryer | JSONL/gzip | 10 | 16,786 | 18,175 | 4.792 / 7.892 / 7.948 |
| Dryer | JSONL/gzip | 60 | 12,321 | 12,675 | 1.383 / 1.716 / 1.509 |
| Dryer | fixed16/gzip | 10 | 13,942 | 15,330 | 6.885 / 7.271 / 2.668 |
| Dryer | fixed16/gzip | 60 | 10,608 | 10,961 | 0.708 / 0.646 / 0.653 |

All 24 trials verified 431,048 print or 3,538 dryer records, including the
unavailable markers. All 16 pre-rename exits left **zero published records**;
the eight post-rename exits exposed the exact session. Even 10-minute chunks
left up to 1,328,938 unpublished bytes for one print. For
[#620](https://github.com/prism3d-app/prism3d/issues/620), account for staged
sessions against storage limits and reconcile them against the owner's
committed inventory before reporting completion or reclaiming bytes.

This measures process exit with the OS page cache intact, not cold storage,
directory sync, power loss, a concurrent reader during rename, or a managed
Storage write and owner database commit. It does not test resuming an active
chunk, automatic salvage, remote storage, or representative workshop hardware.

## Direction for the next slice

- Start [#613](https://github.com/prism3d-app/prism3d/issues/613) with indexed
  samples. Retest dense-only compaction outside the ingest transaction before
  enabling it by default. Measure paced writes, late arrivals, sustained churn,
  multi-reader latency and byte limits with headroom for WAL and pruning.
- Budget ordered recovery inputs separately as required in ADR 0013. For a
  15-second power input, **24 h is 5,760 values per meter** at uninterrupted
  cadence before outage, reconnect or retry events. Test at least 24 h of cursor
  lag and an expired-cursor case, size time *and* bytes at the expected meter
  count, and exercise Filament's committed cursor/session flow. A graph average
  must never substitute for missing input.
- Keep independently decodable archive chunks on the shortlist. Ten-minute
  files narrow the interruption boundary (at full print cadence, 2,400 records
  instead of 14,400) and reduced bytes for the chosen selective print query,
  but meant 180 rather than 30 files. The fixed-width representation decoded
  the dense print faster, but gzip JSONL was slightly smaller. Test both with a
  time limit and a hard decoded-byte limit, real traces, cold media, and failure
  during an active chunk. Do not pick a container or archive default
  from this run.

Before closing [#612](https://github.com/prism3d-app/prism3d/issues/612), repeat
on representative small ARM hardware and deployed storage, use approved traces
or calibrate the generator, and measure large-WAL recovery, true cold/selective
reads and managed archive recovery. The PostgreSQL replay still needs a tier
comparison, concurrent reads, server memory and recovery evidence. Representative hardware
is not a prerequisite for starting #613. These results inform [#96](https://github.com/prism3d-app/prism3d/issues/96)
and [#543](https://github.com/prism3d-app/prism3d/issues/543); they do not select
production limits or a different engine.
