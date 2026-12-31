# Scaling lessons for SNC

For the SNC team (State-Native Compute). Two online games, Game A and Game B, are being
moved from one server to several. This paper keeps every problem with state, order, retries, storage and
recovery that came up, what fixed it, and a test SNC should pass. State of 31 December 2026.

**OBSERVED** was measured or tested. **INFERENCE** is our conclusion. **OPEN** is not solved or not shown.
All numbers come from test copies with made-up players. No real player traffic is in here.

## How to read this report

The game team supplied this field report. Game A is a creature game and Game B is a farming game.
The results describe PostgreSQL-backed applications with synthetic players. The [SNC workload proposals](GAME_WORKLOADS.md)
are a separate interpretation for design review. No SNC performance or deployment claim follows from these numbers.

Keep three environments separate. The architecture table describes the test cluster.
The throughput tables come from a separate single-VM experiment. The failure drills used direct addresses
in the cluster. All three cluster VMs share one physical failure domain.

## Architecture

| Part | Now |
|---|---|
| Kubernetes | 1.37, three nodes, all three control planes. Each is a virtual machine with 4 cores and 15 GB. All run on **one physical host** |
| Game servers in the cluster | Rust, equal copies on different nodes. An early test ran three per game, later ones two. **Test copies only** |
| Live deployment | Separate from these experiments. No live player traffic was measured. |
| Database in the test cluster | PostgreSQL 19.0 under CloudNativePG 1.31. One writer, two streaming followers, one per node, 1 GB memory limit, 50 connections, at most 20 for the game |
| When a write is confirmed | After the writer **and any one follower** have it on disk (`ANY 1`, durability `required`). Without a follower, writes wait. A follower is promoted only when enough copies prove it has every confirmed write |
| Load balancing | The game tests used direct server addresses. End-to-end game failover through the load balancer remains open. |

The app sends a command with an operation ID and the revision it knows. In one transaction the server checks the
revision, saves the player and stores a receipt under that ID. While the receipt is kept, the same ID returns the stored
answer (marked as a repeat). Saves are not kept in server memory between requests, so any copy can answer any player.

## Game requirements and unproven properties

These are requirements. The drills below cover only a subset. In particular, rejecting an old revision after receipt expiry does not establish permanent operation-ID deduplication.

| Rule | Meaning |
|---|---|
| Never lost | A move confirmed to the player survives the death of any one server or database copy |
| Never doubled | One operation ID changes the save at most once, on any copy, also after its receipt is gone |
| Never reordered | One player's changes form one line of revisions. A command with an old revision is refused |
| Never guessed | After a broken connection the client repeats the same ID. It never sends a new one instead |
| Never half | Save, receipt and money change in one transaction or not at all |
| Never revived | A deleted account does not come back through an old backup |

There is no order between different players. Shared things (friends, teams, events) get theirs from the database.

## Case study on per-player queues

**Problem.** Game A processed one saving command at a time per server, whoever the player was. At most 3 of 294
operations could overlap with other players.

**Change.** Every command now takes a turn for its own player only. Independent players no longer share this queue, one player's commands stay in order. Known pattern:
[SQS FIFO groups](https://docs.aws.amazon.com/AWSSimpleQueueService/latest/SQSDeveloperGuide/FIFO-queues-understanding-logic.html),
[Orleans request scheduling](https://learn.microsoft.com/en-us/dotnet/orleans/grains/request-scheduling).

**Result, OBSERVED.** Each player moves a building twice per second. "On time" is answered within 500 ms, counted
against all planned moves. Times are in ms, each the middle value of three windows. The second number in each row is players **per copy**.
For example, 2 × 32 means 64 players in total.

| Copies × players | Version | On time | P50 | P95 | P99 | Slowest | Moves per second |
|---|---|---:|---:|---:|---:|---:|---:|
| 1 × 16 | before | 100% | 24 | 30 | 48 | 88 | 32 |
| 1 × 16 | after | 100% | 25 | 30 | 43 | 75 | 32 |
| 1 × 32 | before | 51.7% | 375 | 685 | 727 | 747 | 45 |
| **1 × 32** | **after** | **100%** | **40** | **59** | **66** | **134** | **63** |
| 1 × 40 | before | 17.8% | 621 | 885 | 926 | 970 | 42 |
| 1 × 40 | after | 91.1% | 200 | 401 | 509 | 714 | 69 |
| 1 × 48 | before | 9.1% | 794 | 1,092 | 1,140 | 1,162 | 42 |
| 1 × 48 | after | 46.2% | 431 | 644 | 671 | 1,412 | 68 |
| 1 × 64 | before | 5.7% | 1,149 | 1,462 | 1,503 | 1,559 | 43 |
| 1 × 64 | after | 20.8% | 571 | 856 | 920 | 1,476 | 73 |
| 2 × 32 | before | 56.6% | 377 | 736 | 814 | 947 | 83 |
| 2 × 32 | after | 100% | 30 | 50 | 59 | 109 | 128 |

Before the change, one copy sustained about 42–45 moves/s at the higher offered loads. Two copies
delivered 83 moves/s at 2 × 32. That is the evidence for scaling under saturation.
After the change, one copy reached 73 moves/s at 64 players. At 2 × 32 the two copies delivered all
128 moves/s offered. That establishes a lower bound on throughput for those windows. Finding the
two-copy limit requires a higher offered load. Database calls per move rose from 18 to 23.

Game B on the same setup, before its own repair (lesson 9):

| Copies × players | On time | P50 | P95 | P99 | Slowest | Moves per second |
|---|---:|---:|---:|---:|---:|---:|
| 1 × 16 | 100% | 79 | 182 | 228 | 287 | 31 |
| 1 × 20 | 93.5% | 258 | 412 | 508 | 708 | 36 |
| 1 × 32 | 25.3% | 598 | 960 | 1,031 | 1,140 | 35 |
| 2 × 16 | 100% | 107 | 205 | 221 | 312 | 63 |

**Reading the percentiles.** They cover sent moves only. A player still waiting skips the next planned move, so an
overloaded run hides part of its delay. That is why "on time" counts the skipped moves too.

**What it does not show.** One kind of move, fresh accounts, no internet, no load balancer, twelve seconds of traffic
per line. It measures the benefit of separate per-player queues in this workload. It says **nothing about SNC's own speed**.

## Repeat the workload

| Input | Value |
|---|---|
| Machine | One virtual machine, 64 cores of an Intel Xeon Platinum 8272CL at 2.60 GHz, 188 GB memory, Linux 7.0. Client, servers and all databases share it, with other work running beside them |
| Not used in this measurement | Kubernetes, load balancer, network between machines |
| Servers | Two request servers and one background process. Two database connections per request server in Game A, three in Game B. Encrypted database connections |
| Database | PostgreSQL 19.0, one writer and two streaming followers in containers with their own volumes, `fsync` on, one follower must confirm |
| Player | A new guest with an own address and session. Game A finishes the island start. Game B plants one strawberry |
| Move | Game A moves its first habitat back and forth, Game B its first plot. Every move is a real saved change with a new operation ID and the next revision |
| Schedule | One move per player every 500 ms for 4 seconds. One open request per player. If it is still open, the next planned move is skipped and counted as late |
| Clock | From the planned start to the checked answer |
| Order | Three rounds, with player count and server order changed between rounds. Each percentile is nearest rank within a window, then the middle of three windows |
| Load of one Game A move | 23 database calls, 13 rows, about 12 KB of write-ahead log. Before the change: 18 calls |
| Check after the run | The number of saved revisions equals the number of confirmed saving commands, the setup included. Saves and receipts are equal in all three databases. The last command of every player is repeated, mostly on the other server, and must return the stored answer |

### Which runs the counts cover

Each listed player has eight planned moves per four-second window and three windows per configuration.
Multiply copies by players per copy before summing. These counts include skipped moves and exclude
setup, reads and replay checks. The team reports that every sent request received an answer.

| Displayed configurations | Players summed across configurations per round | Planned moves across three rounds |
|---|---:|---:|
| Game A before | 16 + 32 + 40 + 48 + 64 + 64 = 264 | 6,336 |
| Game A after | 264 | 6,336 |
| Game B before its repair | 16 + 20 + 32 + 32 = 100 | 2,400 |

The source report also gives aggregate call, move and revision counts without a run manifest that
reconciles them to the displayed rows. We exclude those aggregates from this comparison. Before using
them, obtain the included configurations, window IDs and per-window counters from the game team.
The planned counts above come from the schedule. They cannot establish how many moves committed.

**A fair race** between SNC, PostgreSQL and SpacetimeDB also needs:

1. The same rule for "saved": confirmed only after a second copy has it on disk. A system that confirms sooner
   looks faster without being better.
2. The same rules, player data, schedule, machine and number of connections, with the order of the systems changed.
3. The same check after the run. A fast run with one lost move has failed.

## Failure drills

OBSERVED, single runs in the test cluster, by direct addresses. Times count from the kill or switch
command unless the row says otherwise.

| Drill | Expected | What happened | Cause and correction |
|---|---|---|---|
| Orderly stop of a server during a save | The save finishes, another copy goes on | Saved once after about 0.45 s in both games. The other copy returned the same answer | None needed |
| Hard kill of a Game B server during a save, first tries | Another copy finishes it in seconds | **Failed.** No success within the test. The dead transaction held 13 locks for about 30 s. Nothing confirmed was lost | The database waited 30 s for a silent client. The limit is now 5 s, with faster checks for dead connections |
| The same after the correction, both games | As above | Saved once after 6.2 s (Game B) and 6.1 s (Game A), after two "try again" answers | The lock was gone after 5.3 to 5.4 s, so that limit is most of the wait |
| Another player during the Game A kill | Nothing noticed | **Two reads took about 2 s.** They ended together with the refused saves | INFERENCE: one queue for everybody in the surviving server, as in the case study. A private run showed the same wait with a free database connection |
| Loss of the database writer, Game B | A follower takes over, nothing is lost | Next saved move after 9.1 s, nothing lost | INFERENCE: the caller's next request hung about 8 s on one server. A request to another server then took 0.1 s |
| Loss of the database writer, Game A | As above | First run: the test client gave up after 11 s, both earlier saves were intact. Second run: saved after 11.9 s | INFERENCE: as above, 10 s here. Health checks were green at 4 s, long before the caller's write worked |
| Planned switch of the writer | A short gap | Game B: 7.0 s between good answers. Game A: 6.6 to 6.8 s from the first failed request to the next success. Nothing lost | Servers wait until the deletion journal is checked again |
| Journal program stopped, Game B | Play goes on, no new server opens | Play went on. A new server refused to start | Intended |
| Journal program stopped, Game A | Play goes on | **Failed** at first: 3 of 79 health checks on one copy were red. After the correction 86 of 86 were good on both | Lesson 6 |
| Answer thrown away after the save | The repeat returns it | One change, same answer from two other copies, both games | None needed |

**SNC test:** run every row with the expected result written down first. A green health check is not a working write.

## Lessons

### 1. A queue in one server protects nothing on the next one
Two copies run commands of different players at the same moment. Whatever players share (friends, teams, events)
has to be guarded in the store. **OBSERVED:** two teammates sending chat at the same time through two copies left
101 messages where 100 is the limit. The database function now gives teammates turns.
**SNC test:** two callers on different servers submit changes to the same shared object through its authoritative owner. The limit holds and both get a definite answer.

### 2. The answer can get lost after the save
**OBSERVED:** the answer to a saved move was thrown away before the client saw it, in both games. Repeats on other
copies returned the same answer and moved nothing twice.
**SNC test:** lose the answer after the commit, repeat on another node. One change, the same answer.

### 3. Receipts do not live forever
Game B keeps the last 16 receipts per player, Game A fewer. **OBSERVED** in Game A: a repeat whose receipt was gone
got "unresolved, outdated revision", and the save did not change. That answer does not say whether the move counted.
**SNC test:** repeat a command after its receipt is gone. It is refused, never applied again.

### 4. A dead server keeps its locks
**OBSERVED** in Game B: a server was killed in the middle of a save. Its transaction held 13 locks for about 30 s, and
the player could not play on. With a 5 s limit for idle transactions and quicker checks for dead connections,
another copy finished the move 6.2 s after the kill, after two "try again" answers. It was saved exactly once.
**SNC test:** kill the owner in mid-change. Measure the time to the next good answer and prove the old owner can
no longer write.

### 5. A copied row is no proof of life
One program writes the journal of deleted accounts, and no server may work before that journal was checked. A
row saying "checked" also exists in every restored copy. So the proof is **two locks held by the same living
session**, the second taken only after the check is saved, and a sign of life no older than 3 s (Game A) or 15 s
(Game B).
**SNC test:** restore an old copy that claims to own an object. It must not serve or write.

### 6. "Ready" has to mean every connection
**OBSERVED:** Game A opened its second database connection only when first needed. While the journal program was
away that connection was refused, and health checks failed on a server that had reported ready. Both are now
opened and checked before the port opens. OPEN: after a writer switch a server can again hold only one.
**SNC test:** a node takes traffic only after every path it will use was checked.

### 7. Background jobs need one owner
Billing, refunds and mail run on one named copy, and one separate program keeps the deletion journal. In Game A a
copy without background work refuses to start when it holds the journal program's login. That separates the secrets.
It is **not** a takeover. **OPEN:** nothing hands this work to another machine by itself.
**SNC test:** kill the job's owner. Exactly one new owner goes on, and no job runs twice or is dropped.

### 8. Changing the writer costs seconds
**OBSERVED:** a planned switch to a follower cost about 7 s in both games, an unplanned loss 9 to 12 s. No confirmed
save was lost.
**SNC test:** move ownership under load. Publish the longest gap, not only the average.

### 9. Large answers cost more than the save
**OBSERVED:** Game B misses the first moves at 20 players on one copy. Its transactions stay open about 75 ms while
the SQL needs about 2 ms. For each command the server builds the whole shop list, 428,865 of 450,963 bytes, and
then throws most of it away. The repair is being tested.
**SNC test:** measure how long an object is held, apart from how long the storage takes.

### 10. A restore has to be proven
For the move to another database everybody is locked out first, and then **every row** is compared. A backup taken
during play can only be compared for what both sides must share. **OBSERVED:** a recovery from files leaves the
unlogged sign-of-life table of Game A empty, and used counters may stand up to 32 ahead. Both are normal for
PostgreSQL. Players and servers stay out during a restore, and only the restore's own connections remain.
**SNC test:** recover to an exact point while others write. List every allowed difference in advance.

### 11. Updating copies one by one is a design task
**OPEN:** the next Game A update changes the database so that the old server can no longer run on it. All old
copies must stop first.
**SNC test:** old and new versions work on the same state side by side, and going back is possible.

## Checklist before we call a game scalable

| Milestone | Now |
|---|---|
| Four copies at once | OPEN. Three in an early test, two in the later ones |
| Reconnect through the load balancer after a killed server | Partly. By direct addresses, not through the load balancer |
| Changes to the same player on several copies | Partly, both games. Two commands with different IDs but the same action and revision, sent to two copies at once: one saved, one refused. OPEN: two different actions, and under load |
| Purchase repeated while a server dies | Partly. A repeated made-up purchase notice on two Game A servers gave one purchase. Nothing was killed during it |
| Background job moves to another machine | OPEN. Only stopped and restarted |
| Update with mixed versions | OPEN |
| Database connections run out, then recover | OPEN. Limits are set and counted |
| Growing load over a longer time | Started. 64 Game A or 32 Game B players on two copies, in windows of 4 seconds |

## Not shown yet

- Loss of a whole node, of the physical host, of a disk or of the network between copies.
- Game traffic through the load balancer, and its behaviour when a server dies.
- Real players, real phones, the internet, old accounts with large saves, a mix of all commands.
- Four game servers, a second building, or a database in another house.
- Hours of load, growth of the database, backups during load.
- Real purchases, refunds or account linking on several copies.
- How often the drills would pass. Most ran once or twice.
- Any speed of SNC on these workloads.

## If SNC is tried on a game later

PostgreSQL stays the only authority. SNC gets the committed operations, builds its own state and compares. Then
failure drills, then one low-risk feature. Inventories and purchases come last. No game waits for SNC.

Worth studying first: [SpacetimeDB](https://spacetimedb.com/docs/intro/what-is-spacetimedb), which runs game logic
inside an in-memory database and recovers from [its log](https://spacetimedb.com/docs/reference/internals/commitlog),
and simulators that run the real code with injected faults:
[FoundationDB](https://apple.github.io/foundationdb/testing.html),
[TigerBeetle](https://tigerbeetle.com/blog/2026-08-20-protocol-aware-dst).

## Evidence trail

Adapted from the game team’s 31 December 2026 report, `GAME_SCALING_LESSONS.md`.
The team maintains the scaling notes, the two game reports, the backup-store notes and the per-player queue experiment
in its own repositories. Raw logs and load drivers were
offered on request and are not included here. Preserve those inputs and the per-window counts before using these
figures as a reproducible baseline. Add later runs as dated observations with their own conditions.
