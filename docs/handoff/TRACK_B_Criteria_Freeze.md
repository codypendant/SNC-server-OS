# Track B criteria freeze (2026-12-04)

- **Approval:** Codex approved `FREEZE_PROPOSAL.md` revision 3 and PR #216 in its final review
  ([TRACK_B_Freeze_Codex_Review_3.md](TRACK_B_Freeze_Codex_Review_3.md)): "THE TRACK B FREEZE PROPOSAL HAS CODEX
  SIGN-OFF". The thresholds and scope are cody's P-G1 approval of 2026-11-22 ([PR186_Owner_Decisions.md](PR186_Owner_Decisions.md)).
- **Freeze approved:** Codex approved #217 ([TRACK_B_Criteria_Freeze_Codex_Review.md](TRACK_B_Criteria_Freeze_Codex_Review.md)).
- **Freeze commit:** `833ef2280d597f409bf12537087f1914e6444fbc` (PR #217, squash-merged to main 2026-12-04). Tree `4ae19f9ddfabd8cc46d35d4801e0d8c0cd0ae345`.
- **Nothing changed in review:** every open item is set from the reviewed proposal; no threshold, SLO, probe rule or
  tuning choice differs. No comparative number existed at the freeze.
- Any later change to these files is a new commit, reported next to the results.

| File at the freeze commit | sha256 |
|---|---|
| `bench/results/dc1-trackb/CRITERIA.md` | `5f777bb0a9fc1fe2b86ef821397bb169df5161775df53af063ae375862f9d100` |
| `bench/results/dc1-trackb/FREEZE_PROPOSAL.md` | `f8061aa317d31686a8edde8190fc6f27568b6de3ad6bbde13d5b042f1349afe8` |
| `bench/results/dc1-trackb/OUTBOX_DESIGN.md` | `ac9b3593c6bfe67d3a91b8002a4609a2aedbcd7095e898dfeca323aff5e83d75` |
| `bench/results/dc1-trackb/tuning.json` | `a959d3b67b5a9dec80e83ae56e1915b2859c450163c783ca1354cbfcd0d5081b` |
| `bench/results/dc1-trackb/pins.json` | `4c47a35a8f61c2be5f3219ed60852367bb63c2cf07db06889b212a64591acc02` |
| `docs/DIRECTION_COMPARISON_PLAN.md` | `b7d6c836e40414f0ec8b6c9f7fafb772f1f8a65ae5522ff6d7fe4ace48c93121` |
| `bench/pilot_plan.json` | `568e9874e61480647c600fe6c52f44965331081d1d82f7a5f01b2875a87968c7` |
| `bench/resp_bench.cpp` | `604d986f93b4fce1b9350cfea992a657f1418d3292159dc32a3c89afc96eee26` |
| `bench/net_bench.cpp` | `5d3b38b627bc90ba784ad8d18d03446ad28030163a60548186ea9fdf0bee02fb` |
| `bench/identity.py` | `09c791ba62c112dfd6d45cbf552452c9b0f6aecd63b13b7dd49f66db9e33145b` |
| `bench/restate/Cargo.lock` | `e1120d1c66687d6d8a357da0d7c92db9147317e58aa1c3dd44ab625ede035117` |

## Executables and harness
| Component at the freeze commit | Identity |
|---|---|
| SNC engine `src`, `include` | git trees `37933766f65f008e37ac1fe972b1a0467f12d01d`, `0dd4d93824a04d9c9368758434759ee9c19b9aa4` |
| Durability harness `bench/durability` | git tree `4e3cd08844913e9aa0a6a3befcdef9316ec8d303` |
| PostgreSQL schema and outbox `bench/postgres` | git tree `b5aa0960f18425f41dda98e07f48048689a4d59c` |
| Restate service and build `bench/restate` | git tree `7052ea54eb606134851c27e177e24bd3488ca774` |
| PostgreSQL 18.7 | PGDG `18.7-1.pgdg24.04+5` (server, client, jit), libpq `19.0-2.pgdg24.04+1`; `postgres` sha256 `df805747fc4c776f9d0161a331fb1d8cd9f1349bed0b0cf5c4c924e20a1fbd2c` on the VMs |
| Restate 1.8.1 | release tarball sha256 `56f12ccc54ee227657d4d8b070622849977444425184ee242a33e3ccc28bf745` (`build.sh`); `restate-server` sha256 `50f37c08c61d5a50cc7f185934965cb7f5af28fd312b57d51edf8a4b03cc4d66`; Rust SDK 0.13.0; Rust 1.97.0 |
| `resp_bench`, `net_bench`, `snc_server` | built from the freeze commit on each host; binary hashes are per host and recorded by `identity.py` |

## Tuning configurations and their qualification
The 36 entries of `tuning.json`. "Entry sha256" is the sha256 of the entry as canonical JSON
(`json.dumps(entry, sort_keys=True, separators=(",", ":"))`). Each passed the dm-log-writes qualification (20 positive
marks, negative controls rejected, 8 client threads) on GitHub VMs at PR #216 head `b2b36048`, whose harness files have
the same hashes as at the freeze commit (the records' `commit`, `b05c3ffe`, is GitHub's test merge of `b2b36048` into
`96ae08f8`). RS-09 and RS-12 overloaded the VM on their first attempt (the load did not drain) and passed on their one
allowed rerun, which is what the records hold (`CRITERIA.md`, limitations). The qualification record of each, with its full `identity.py --config` output
(dirty false, effective configuration equal to the entry), is `bench/results/dc1-trackb/qualification/ID.json`, taken
from the job logs; "VM identity output sha256" is the hash that record carries, checked against its output.

| ID | Entry sha256 | VM identity output sha256 |
|---|---|---|
| PG-01 | `e88692d4dc126f910864a12e1b7c709e06bb400f911e86744afbe4cfe1a52632` | `d24da9a729de30980aeb178eaa0197dda96ef982e85413544eb8eb9c8b4815f1` |
| PG-02 | `1df677973abadb82c984a57033fd24c245577127ade9309f586dd0885a8dd5d4` | `bf32bb97eee528ac2ad01eadb9876462594ad72ec4821203641f57d775d378f1` |
| PG-03 | `f61f96b5879fd28197f0a2d9e2fe60ceab271a2e6a2cad307a544abf29cf5cfd` | `3634b38e2b51d3d6da789527571c763127c22bb1e86982277f1a4b21d3cb3ea1` |
| PG-04 | `fa942382af45c92f2d7bdf2c08026d5db6ddff0f1f92e02d32d961a97c46a2e6` | `741895888dca1b4225c0f45ee7a9d2702e5259d3ced7bfdc6f1ae67b9e48d700` |
| PG-05 | `9e4a1d388f25503e6d66dc5f70581ea2c8bd8795e03534941b7daf5f25ebf000` | `f1568645aede582b48c8f66a8f638f2e96799b06f32f3fd1eeee0ad4b3fb078b` |
| PG-06 | `074f61c05e5ea27a4ff9509d3ff88d7031a7692eb2f756ae35edea17d8e54404` | `4fb8288d556ea2cdb79552cc9515c13aed2464c287908aca782b7e55d69dd7aa` |
| PG-07 | `d0e698bdef56c44f231b67314c6e62917239cfee20bf1ac695c959904ac89c8e` | `1be53618d63463f5b4b189610d940bf3e2ceb4ac38231d20ba99e65ebfbe258e` |
| PG-08 | `b45ec2a652d1a5213fb00328bdbcc7557e67bb104f0b7f87d31a2793fa1d9ed3` | `ba7f5364c923536c4d5825a4dda51f6f4bdbfccd8cf01d4c6ceaccc40e09fef4` |
| PG-09 | `bfb581cb5fd13f71b6514939706b6a4ce6021c1c1d4f48cedfd0865bf5289140` | `360430969d257969f01ccdead4abf86d4cd0332b350db317fb5f07e497f1faa6` |
| PG-10 | `e6848342c6a5d816e119eff751bc15969470667868f12e742b767b3fec1b216a` | `5472035724b8c16ba4538dd47eba9a08dda039bfc25dcec4b1d9e147a07f3f2a` |
| PG-11 | `948d4e5b1653734297a60656806c2d9e9aa4c12c2819b7c1fe4966bbfbdce788` | `3ffe1aafeeae3e0ed711f7cf794f1809d4fc2cdf9b012c411e3d97c91c8004d4` |
| PG-12 | `7a6c7b51f484a63e8fb45bbbd359764712c51d7854dd25ea0c784aa6ac2b60c1` | `4da0608d4baf8fcc00bcc7f54a2853606637a1ad51e2cd56d3985ca7dcd8a720` |
| OB-01 | `013b66f5d545ae4415dae0107484a3acf231b431cd1c4abd8cb085ad250248e8` | `12d5a446f1e5f4a65f800495ebbbf4852426fd0aa03d465703377d2ed4868f2f` |
| OB-02 | `5b8551bf464281b9cb4e07599b7337ee23f962f0ea6530efe08518e05f81be05` | `1f4e1f6baa56c3790fa5f9738e083db35ed7292fc45d65bcbc79a5bd642b705d` |
| OB-03 | `57cba9c278e8519578ad849de8b586c1e2f0a3905c724d1edd983ee6b7b9bd88` | `1434fa9ee8c63785221707b9d5be8fa147aa85e8bd7e55136cef4f07b79fe4d1` |
| OB-04 | `01109e2d50116379e2dbf4e663ade476268b8bbaec597e6684ccb99f3e3326d2` | `86f90476d3164022c1cfff69baeb8cfe023c220dea22edcb3d4635f9be8c4c72` |
| OB-05 | `45ec8e733482705448005ebdd025b850711df063280feaaa03758e58e23ed966` | `86522bca2ff0925f039457eec3214ebbff033a305c19c2681d0fe0cb70b2aed5` |
| OB-06 | `1b019653136edddf5d06fb0b9218a2d3d6075b91859ede389f499b2005719bc1` | `79e69a7cea17185ad6ae7a0c3119eacc158512096a43a4d3736cc69d630bf817` |
| OB-07 | `395f1ed0a4bada83a87d521e68e61280ec861ac72e61f1d79010b221369a1b5a` | `08fe54a3aec65e5a81aa72f95521b5718ce9a49713a37e78959858253a52e47e` |
| OB-08 | `25257a6de26b3db09627b8425689dd9e26b79b039a318a56a4c002fba91a5f0c` | `c9b34fd337c74c7e242788addf433090834b4031fbf14c354f8e6012d2499ebc` |
| OB-09 | `b2e54b4b717449363a4e06920572947ff0ad7bb3352dbe450c2e947c5e62d40a` | `290f582994096a62d06a1ac40c00efb7ecc3fd0f29022071aefa9d6902c7f790` |
| OB-10 | `ad7ce4b5a096385b9329444e0d960dba15bed0c5335dcb7f7f992ba10b4b6204` | `e68344fddea1e5b3d59113ace7a4b55ec7f81f67904b088b7783b09fa3b4f248` |
| OB-11 | `a4bfb7345fa6e4c66522c14294e371339580b2d4b816cd82bfb33057cd5f0a57` | `dcc50179aa57b462b5bb1291103bf5a4b8a0ac54c9df699e0320823be437d451` |
| OB-12 | `192371ad5ac142e4378a62c68af4946684283cd9e76d1c2607971ce3bccccc43` | `8cdb71e2f80162bf314a3bd40293fe40fec39f151011e3db361b4d5a78508d06` |
| RS-01 | `bb6e88dcbe3e8d35d10be69acec72ed095f68597f7862dbb7e01ab5a4e0e2a11` | `462b55ba28a3ee42e1222ab0b62f00ada818634f8e9672ce75044056e6c23951` |
| RS-02 | `8f7565f68200120cbd4cb52b6cbad8982f064cc7f4aaf035bc7fd754dae1e564` | `f5f6e15f5c56d4d76c74da0bc08144d60506ddd2f0450d89ab7e8c471e21697b` |
| RS-03 | `a6053cebb961a65fa0d8169c74f6634ec79e94dfcb1442ec4f33172c6364ffb1` | `b6918b760a7dbab64d4ed2ca30271c698098a9bc75c9fcf99e3469b45c91839b` |
| RS-04 | `d18b4c27d3e4413953b7a848f48d24d3a1bf36399cc696fd980760ba085c786a` | `086b9864f112993c57d7496b8cf7506a0178484aea35ae961c9dfb76674772cb` |
| RS-05 | `cdedcaa92f5b98ba0892c585b47beaec671d4b6352c7d3a0a8d02da7949a94d4` | `d71fe9ed270a4f40f3b58584db2842c2edb1a1b42202e7ff93be3779719e82d0` |
| RS-06 | `d41c9de28be74e1d691d494a64a2314c9e0c24c8d214bfbbf151a3dccc1f636a` | `2d7a6e7ffe1055c399807cd277e5f46b023f3f058864c55a1a7eb6716f652585` |
| RS-07 | `83313b799ad3c437c659d72fa78ec556ef81808e4f3e688db93ba5ebaad57837` | `4be8396e671f05dafe43360b9524dbecd018688e944c14249206318f2e6c3731` |
| RS-08 | `ec7cd0e62c47fbc0d57f3c1542fee59dbe0eaafd367bfd41d25ff524a9696ca2` | `e8b1012a699593565d736e132ed0f1f9924c350e12132583e92abd4f11fbcf66` |
| RS-09 | `f1e15edd49745d33254b78a50853f6eeccdc149833574120279d2041523f0b87` | `4707a45c140fbbed6329e23b71ba43c5fe1f587c11295b3d8a74eda337c726bc` |
| RS-10 | `732684e430a5324eac26c2c6d899b984d72297dba576eecd04176b1c7ec1227c` | `d3cf29a54342ff020e5e8f8258736f285cc154799f0a88441e8d82d963457284` |
| RS-11 | `460172bea5df261adc7aa10ea2e9cc27c56f0295dd4059e4965cdb5fe5eb8371` | `09229b362cc320fe2de02665479dbe3951e6be7141e3b4165be5002444d0dc14` |
| RS-12 | `eba0c4ca1e6c894942ff308d39c98ae9ab6bb90cdcf7d13b9e9350843b470c64` | `9333494be8609f3c6bb4e7d9b88b5ceb43d31f86dcc1de443b699f4d1f2a65e0` |

## Commands
- **Qualification (GitHub VMs):** `.github/workflows/qualify.yml` runs, per configuration,
  `sudo python3 bench/durability/qualify.py ID /usr/lib/postgresql/18/bin` (PostgreSQL and outbox) or
  `sudo bash -c "ulimit -n 65536 && python3 bench/durability/qualify.py ID none"` (Restate). `qualify.py` sets the
  configuration's environment, runs `bench/identity.py KIND WHERE --config ID`, then
  `bench/durability/dlw.py run --build-replay-log` with the load and check commands it lists.
- **R640 identity:** card `docs/r640/TB_IDENTITY.md`, which runs `python3 bench/r640_identity.py OUT
  /usr/lib/postgresql/18/bin`: `identity.py --config` for all 36 under the same environment, then
  `identity.py compare` with each VM record.
- **TB-1:** card `docs/r640/TB1_RESTATE_PROBE_READ.md`, which runs `bench/restate/tb1_run.sh OUT SCRATCH` (RS-01).
- The comparative run commands are set by the campaign cards, under `CRITERIA.md`.

## Gates before any decisive B1/B2 run
1. R640 identity: TB-ID reports 36 of 36 ok. PASSED 2026-12-04, see `bench/results/dc1-trackb/TBID_RESULT.md`.
2. TB-1, Restate's probe read under the B2 workload on the R640. Run 2026-12-04 and reported in `bench/results/dc1-trackb/TB1_RESULT.md` (INCOMPLETE: 2,500 ops/s ran, 100% probe misses; 5,000 ops/s saturated). Not used to pick a read.
3. Each configuration's 10 s `blktrace` sample showing flush or FUA requests, at its first R640 run.
4. The limitations listed in `CRITERIA.md` stay attached to every result.

Known gap in `identity.py` (hash-frozen, so not changed here): its Restate `restate config` lines include any
`--dump-config` line containing "wal", which also catches `no-proxy = ...` copied from `NO_PROXY`. A host whose
`NO_PROXY` contains "wal" would show a false DIFF, which fails closed.
