cmake_minimum_required(VERSION 3.20)
project(snc VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
if(NOT CMAKE_BUILD_TYPE)
  set(CMAKE_BUILD_TYPE RelWithDebInfo)
endif()

find_package(Threads REQUIRED)
find_library(MIMALLOC_LIB mimalloc REQUIRED)
find_library(XXHASH_LIB xxhash REQUIRED)
find_library(URING_LIB uring REQUIRED)
# Upstream OpenSSL LTS, built static by tools/build_openssl.sh
# (docs/PORT_AUTHENTICATION_DESIGN.md 8); not the distribution's.
set(OPENSSL_ROOT_DIR /opt/openssl-3.5.10 CACHE PATH "OpenSSL prefix")
set(OPENSSL_USE_STATIC_LIBS TRUE)
if(NOT EXISTS ${OPENSSL_ROOT_DIR}/lib/libssl.a)
  message(FATAL_ERROR "No OpenSSL in ${OPENSSL_ROOT_DIR}: run tools/build_openssl.sh")
endif()
find_package(OpenSSL 3.5 REQUIRED)

add_compile_options(-Wall -Wextra -Wno-missing-field-initializers)

set(SNC_CORE_SOURCES
  src/core/object_id.cpp
  src/core/allocator.cpp
  src/core/pages.cpp
  src/core/registry.cpp
  src/core/shard.cpp
  src/core/engine.cpp
  src/core/storage.cpp
  src/core/replication.cpp
  src/core/seed.cpp
  src/core/session.cpp
  src/core/slot_state.cpp
  src/core/cluster.cpp
  src/core/placement.cpp
  src/core/links_generation.cpp
  src/core/node_link.cpp
  src/core/wal_format.cpp
  src/net/conn_set.cpp
  src/net/server.cpp
  src/net/client.cpp
  src/net/cluster_client.cpp
  src/types/account.cpp)

add_library(snc_tls src/net/tls.cpp)
target_include_directories(snc_tls PUBLIC include)
target_link_libraries(snc_tls PUBLIC Threads::Threads PRIVATE OpenSSL::SSL OpenSSL::Crypto ${CMAKE_DL_LIBS})

add_library(snc_core ${SNC_CORE_SOURCES} src/native/runtime.cpp)
target_include_directories(snc_core PUBLIC include)
target_link_libraries(snc_core PUBLIC snc_tls Threads::Threads ${MIMALLOC_LIB} ${XXHASH_LIB} ${URING_LIB})

# The same core on the Seastar backend (docs/SEASTAR.md). Off by default:
# needs a Seastar build, e.g. -DSNC_SEASTAR=ON -DCMAKE_PREFIX_PATH=<seastar prefix>.
option(SNC_SEASTAR "Build snc_bench_seastar on the Seastar runtime backend" OFF)
if(SNC_SEASTAR)
  find_package(Seastar REQUIRED)
  add_library(snc_core_seastar ${SNC_CORE_SOURCES} src/seastar/runtime.cc)
  target_include_directories(snc_core_seastar PUBLIC include)
  target_link_libraries(snc_core_seastar PUBLIC snc_tls Seastar::seastar Threads::Threads ${MIMALLOC_LIB}
                        ${XXHASH_LIB} ${URING_LIB})
  set_target_properties(snc_core_seastar PROPERTIES CXX_STANDARD 23)
  add_executable(snc_bench_seastar bench/snc_bench.cpp)
  target_link_libraries(snc_bench_seastar PRIVATE snc_core_seastar)
  set_target_properties(snc_bench_seastar PROPERTIES CXX_STANDARD 23)
endif()

enable_testing()
foreach(t test_rate_schedule test_object_id test_local_map test_pages test_runtime test_execute test_persistence test_crash test_net test_transfer test_replication test_cluster test_migrate test_resend_refusals test_late_copy test_proof test_placement test_stage_chain test_gauges test_s1_admission test_s2_pacing test_s3_writeback test_lifecycle test_s4_sync_tokens test_admin_loop test_wal_capacity test_intake test_xnode test_io_yield test_create_ids test_lease_authority test_afr_r33 test_spare_take test_wal_write_cap test_u7 test_index_crash test_conn_set test_afr_r42 test_lease_wire test_tls test_ckpt_stale test_restart_classify test_request_order test_standby_term)
  add_executable(${t} tests/${t}.cpp)
  target_link_libraries(${t} PRIVATE snc_core)
  add_test(NAME ${t} COMMAND ${t})
endforeach()
target_link_options(test_wal_write_cap PRIVATE -Wl,--wrap=_ZN3snc9sri_writeEimPKvjbPFvPviES2_)
target_link_options(test_afr_r33 PRIVATE -Wl,--wrap=fsync -Wl,--wrap=fdatasync)
target_compile_definitions(test_lease_authority PRIVATE SNC_CTL="$<TARGET_FILE:snc_ctl>")
add_dependencies(test_lease_authority snc_ctl)
add_executable(test_io_fence tests/test_io_fence.cpp)
target_link_libraries(test_io_fence PRIVATE snc_core)
target_compile_definitions(test_io_fence PRIVATE SNC_SOURCE_DIR="${CMAKE_SOURCE_DIR}")
add_test(NAME test_io_fence COMMAND test_io_fence)
# The byte vectors of docs/formats/, checked against the engine's code and real processes.
add_executable(test_format_vectors tests/test_format_vectors.cpp)
target_link_libraries(test_format_vectors PRIVATE snc_core)
target_include_directories(test_format_vectors PRIVATE ${CMAKE_SOURCE_DIR}/tools)
target_compile_definitions(test_format_vectors PRIVATE SNC_SOURCE_DIR="${CMAKE_SOURCE_DIR}"
                           SNC_SERVER="$<TARGET_FILE:snc_server>" SNC_WITNESS="$<TARGET_FILE:snc_witness>")
add_dependencies(test_format_vectors snc_server snc_witness)
add_test(NAME test_format_vectors COMMAND test_format_vectors)
add_executable(test_tls_write tests/test_tls_write.cpp)
target_link_libraries(test_tls_write PRIVATE snc_core OpenSSL::SSL)
# ha::Conn with SNC_HA_KEEP=0: never a KEEP (K0, docs/CONTROL_CONNECTIONS_DESIGN.md 4.2)
add_test(NAME test_admin_loop_keep_off COMMAND ${CMAKE_COMMAND} -E env SNC_HA_KEEP=0 $<TARGET_FILE:test_admin_loop>)
# test_migrate's probe with keep-alive off (SNC_HA_KEEP=0): one scenario with a node restart
add_test(NAME test_migrate_keep_off COMMAND ${CMAKE_COMMAND} -E env SNC_HA_KEEP=0 $<TARGET_FILE:test_migrate> copied/src-restart)
# test_migrate refuses a run its host's connection table cannot hold
# (docs/TEST_MIGRATE_CONNECTION_CHURN.md): one scenario needs 2,000 entries;
# with 1,144 free it refuses, exits non-zero and says why; with 3,144 free, or
# with no conntrack files at all, it runs that one scenario to the end.
set(ct_fix ${CMAKE_CURRENT_SOURCE_DIR}/tests/fixtures/conntrack)
add_test(NAME test_migrate_conntrack_refuses
         COMMAND ${CMAKE_COMMAND} -E env SNC_MIGRATE_CONNTRACK_DIR=${ct_fix}/full $<TARGET_FILE:test_migrate> prepared/driver/abort)
set_tests_properties(test_migrate_conntrack_refuses PROPERTIES WILL_FAIL TRUE)
add_test(NAME test_migrate_conntrack_says_why
         COMMAND ${CMAKE_COMMAND} -E env SNC_MIGRATE_CONNTRACK_DIR=${ct_fix}/full $<TARGET_FILE:test_migrate> prepared/driver/abort)
set_tests_properties(test_migrate_conntrack_says_why PROPERTIES
                     PASS_REGULAR_EXPRESSION "connection table has 261000 of 262144 entries in use; 1 scenarios need about 2000 more")
add_test(NAME test_migrate_conntrack_room
         COMMAND ${CMAKE_COMMAND} -E env SNC_MIGRATE_CONNTRACK_DIR=${ct_fix}/room $<TARGET_FILE:test_migrate> prepared/driver/abort)
add_test(NAME test_migrate_conntrack_absent
         COMMAND ${CMAKE_COMMAND} -E env SNC_MIGRATE_CONNTRACK_DIR=${ct_fix}/absent $<TARGET_FILE:test_migrate> prepared/driver/abort)
set_tests_properties(test_migrate_conntrack_room test_migrate_conntrack_absent PROPERTIES
                     PASS_REGULAR_EXPRESSION "test_migrate: 1 scenarios in [0-9.]+ s \\(1 lanes\\): ok")
# A hung S3 test fails the suite instead of stalling it (a CHECK failure
# exits with the engine running, which can hang under a sanitizer).
set_tests_properties(test_s3_writeback test_lifecycle test_s4_sync_tokens test_intake test_xnode PROPERTIES TIMEOUT 2400)

add_executable(snc_bench bench/snc_bench.cpp)
target_link_libraries(snc_bench PRIVATE snc_core)

add_executable(baseline_bench bench/baseline_bench.cpp)
target_link_libraries(baseline_bench PRIVATE snc_core)

add_executable(snc_server tools/snc_server.cpp)
target_link_libraries(snc_server PRIVATE snc_core)
add_executable(snc_ctl tools/snc_ctl.cpp)
target_link_libraries(snc_ctl PRIVATE snc_core OpenSSL::Crypto)
add_executable(snc_witness tools/snc_witness.cpp)
target_link_libraries(snc_witness PRIVATE snc_tls Threads::Threads)
target_include_directories(snc_witness PRIVATE ${CMAKE_SOURCE_DIR}/include)
# ha::Caller trace labels: no work with tracing off, correct paths with it on
add_executable(test_ha_caller tests/test_ha_caller.cpp)
target_link_libraries(test_ha_caller PRIVATE snc_tls Threads::Threads)
target_include_directories(test_ha_caller PRIVATE ${CMAKE_SOURCE_DIR}/include ${CMAKE_SOURCE_DIR}/tools)
add_test(NAME test_ha_caller_trace_off COMMAND ${CMAKE_COMMAND} -E env --unset=SNC_TRACE $<TARGET_FILE:test_ha_caller>)
add_test(NAME test_ha_caller_trace_on COMMAND ${CMAKE_COMMAND} -E env SNC_TRACE=1 $<TARGET_FILE:test_ha_caller>)
# Kept TLS connections close when a peer chain certificate expires (R1, R2)
add_executable(test_tls_keep tests/test_tls_keep.cpp)
target_link_libraries(test_tls_keep PRIVATE snc_tls OpenSSL::SSL Threads::Threads)
target_include_directories(test_tls_keep PRIVATE ${CMAKE_SOURCE_DIR}/include ${CMAKE_SOURCE_DIR}/tools)
add_test(NAME test_tls_keep_leaf COMMAND test_tls_keep leaf)
add_test(NAME test_tls_keep_intermediate COMMAND test_tls_keep intermediate)
add_test(NAME test_tls_keep_conn COMMAND test_tls_keep conn)
find_program(PYTHON3 python3)
if(PYTHON3)
  add_test(NAME test_ports COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_ports.py)
  add_test(NAME test_d02_sb_q3 COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_d02_sb_q3.py)
  add_test(NAME test_witness COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_witness.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_async_failover COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_async_failover.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_lease_witness COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_lease_witness.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_snc_bench_cli COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_snc_bench_cli.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_refound_state COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_refound_state.py ${CMAKE_BINARY_DIR})
  foreach(t test_replication test_afr_r33 test_tls test_tls_write)
    add_test(NAME ${t}_tls COMMAND ${CMAKE_SOURCE_DIR}/tests/tls_variant.sh $<TARGET_FILE:${t}>)
  endforeach()
  add_test(NAME test_port_auth COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_port_auth.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_tls_edges COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_tls_edges.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_port_auth_admin COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_port_auth_admin.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_port_auth_client COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_port_auth_client.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_kept_move COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_kept_move.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_build_openssl COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_build_openssl.py)
  add_test(NAME test_afr_r33_proc COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_afr_r33.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_control COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_control.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_health COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_health.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_primary_lease COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_primary_lease.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_proven COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_proven.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_standby_term_pair COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_standby_term_pair.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_promote_guard COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_promote_guard.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_two_copy COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_two_copy.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_empty_primary COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_empty_primary.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_restart_yield COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_restart_yield.py ${CMAKE_BINARY_DIR})
  # HEALTH and failover baseline before persistent control connections
  # (docs/CONTROL_CONNECTIONS_DESIGN.md 5, A2; section 6).
  add_test(NAME test_health_baseline COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_health_baseline.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_gauges_admin COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_gauges_admin.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_ckpt_cli COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_ckpt_cli.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_ckpt_errors COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_ckpt_errors.py ${CMAKE_BINARY_DIR})
  # snc_server's default shard count follows the process's CPUs (docs/CPU_PLACEMENT_R1.md D2).
  add_test(NAME test_default_shards COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_default_shards.py
           ${CMAKE_BINARY_DIR})
  set_tests_properties(test_default_shards PROPERTIES SKIP_RETURN_CODE 77)
  # A cluster member's shard count is its group's (docs/SHARD_COUNT_D3.md).
  add_test(NAME test_cluster_shards COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_cluster_shards.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_cluster_map COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_cluster_map.py ${CMAKE_BINARY_DIR})
  # Listener bind address and AUDIT NAME (AFR-F-02, docs/LISTENER_EXPOSURE.md).
  add_test(NAME test_listen_exposure COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_listen_exposure.py
           ${CMAKE_BINARY_DIR})
  # Startup refusals exit with their reason, never abort (docs/STARTUP_ERRORS_D4.md).
  add_test(NAME test_startup_errors COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_startup_errors.py
           ${CMAKE_BINARY_DIR})
  # Command line, admin port and stop of one durable shard; tests/run_on_engine.py runs it on snc_rs_server too.
  add_test(NAME test_server_cli COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_server_cli.py ${CMAKE_BINARY_DIR})
  # N1: a new primary's space UUID is generated or the --control map's (docs/AFR_SPACE_LINEAGE.md).
  add_test(NAME test_space_n1 COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_space_n1.py ${CMAKE_BINARY_DIR})
  # LB-T2, T2b, T3, T6: every node mints from blocks of the lease authority it names
  # (docs/AFR_LEASE_BLOCKS_FIRST_START.md).
  add_test(NAME test_lease_blocks COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_lease_blocks.py ${CMAKE_BINARY_DIR})
  # A log that lost files, a start or a shard count change cut short at every step (docs/RUST_STAGE2_DESIGN.md).
  add_test(NAME test_missing_log COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_missing_log.py ${CMAKE_BINARY_DIR})
  # A retry is bound to its request; a refund waits for the delete it reports (docs/RUST_STAGE3_DESIGN.md).
  add_test(NAME test_retry_refund COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_retry_refund.py ${CMAKE_BINARY_DIR})
  # A standby and a primary made of bytes: every Hello, stray connections, records, bounded memory (AFR-R-15).
  add_test(NAME test_node_link COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_node_link.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_link_bytes COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_link_bytes.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_link_transfers COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_link_transfers.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_standby_link COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_standby_link.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_primary_link COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_primary_link.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_seed_link COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_seed_link.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_witness_talk COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_witness_talk.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_starts COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_starts.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_disk_order COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_disk_order.py ${CMAKE_BINARY_DIR})
  # Room for refunds, and a received transfer whose source is gone (docs/TRANSFERS.md).
  add_test(NAME test_transfer_room COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_transfer_room.py ${CMAKE_BINARY_DIR})
  # LB-T4, T4b, T4c: one node on one witness grows to a pair.
  add_test(NAME test_lease_growth COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_lease_growth.py ${CMAKE_BINARY_DIR})
  # The backup and restore procedure (docs/BACKUP_RESTORE.md).
  add_test(NAME test_backup_restore COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_backup_restore.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_fail_closed COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_fail_closed.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_lineage_move COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_lineage_move.py ${CMAKE_BINARY_DIR})
  # Every MOVE request by hand: answers, order, loss, sessions, two drivers at once (docs/MIGRATION.md).
  add_test(NAME test_moves COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_moves.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_s1 COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_s1.py ${CMAKE_BINARY_DIR})
  # Pre-baseline readiness (docs/EXPERIMENTAL_BASELINE.md section 5): the
  # scenarios of the fixed code (B1: q3_runtime; B2: q5_catchup_race and
  # test_sync_readiness; B3: b3_stalled_catchup). The long ones (q1_blocked,
  # q4_delayed*, q3_runtime20) run by name.
  add_test(NAME test_profile_check COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_profile_check.py)
  add_test(NAME test_baseline_retry COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_baseline_retry.py
           ${CMAKE_BINARY_DIR} q1_kill q1_stop q1_stall q5_kill_kill q5_catchup_race b3_stalled_catchup r11_guard)
  add_test(NAME test_sync_readiness COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_sync_readiness.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_baseline_move COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_baseline_move.py
           ${CMAKE_BINARY_DIR} q2_lost_move q10_sealed q10_committed)
  # D.2 with processes (docs/CROSS_NODE_EXCHANGE_DESIGN.md 8.1); x9 (mixed
  # version) runs by name with --old, a build of the last D.1 commit.
  add_test(NAME test_xnode_proc COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_xnode_proc.py
           ${CMAKE_BINARY_DIR} x6 x7 x7b x7b_reads x33)
  add_test(NAME test_baseline_ha COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_baseline_ha.py
           ${CMAKE_BINARY_DIR} h1_measurement q3_runtime q3_restart q4_normal)
  # The causal order of NOT READY and READY (docs/SYNC_READINESS.md 7).
  add_test(NAME test_ready_order COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_ready_order.py
           ${CMAKE_BINARY_DIR})
  # A running checkpoint does not hold failover (docs/CHECKPOINT_FAILOVER.md).
  add_test(NAME test_ckpt_failover COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_ckpt_failover.py
           ${CMAKE_BINARY_DIR})
  # F8: Paxos ballots after a witness restart (docs/PAXOS_BALLOTS.md).
  add_test(NAME test_paxos_ballots COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_paxos_ballots.py
           ${CMAKE_BINARY_DIR})
  # Witness hardening before the baseline freeze (docs/PAXOS_BALLOTS.md 9).
  add_test(NAME test_witness_hardening COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_witness_hardening.py
           ${CMAKE_BINARY_DIR})
  # G2 at the lab's campaign boundaries (docs/PAXOS_BALLOTS.md 9.1).
  add_test(NAME test_lab_witness_guard COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_lab_witness_guard.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_index_wire COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_index_wire.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_system_objects COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_system_objects.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_pilot COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_pilot.py)
  add_test(NAME test_s6 COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_s6.py)
  # net_bench --rate (open loop) and --mix (PR #61 review).
  add_test(NAME test_net_bench_rate COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_net_bench_rate.py
           ${CMAKE_BINARY_DIR})
  add_test(NAME test_witness_state COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_witness_state.py ${CMAKE_BINARY_DIR})
  add_test(NAME test_net_bench_verify COMMAND ${PYTHON3} ${CMAKE_SOURCE_DIR}/tests/test_net_bench_verify.py
           ${CMAKE_BINARY_DIR})
  # CI tiers (docs/CI.md). "slow" = about a minute or more serially on a
  # 4-core runner; CI runs `ctest -LE slow` on every pull request and the
  # whole suite (slow tests included) on pushes to main, nightly and on demand.
  set_tests_properties(test_xnode test_health test_health_baseline test_fail_closed test_backup_restore test_s1 test_baseline_retry test_sync_readiness
                       test_baseline_move test_baseline_ha test_ready_order test_missing_log PROPERTIES LABELS slow)
  # The process tests CI runs again with every snc binary in TLS mode:
  # SNC_TEST_TLS=1 and tests/tls_suite on PYTHONPATH (tests/tls_suite.sh).
  # Not test_lab_witness_guard: bench/lab/lab.py starts its processes through
  # a shell, which the launcher does not reach.
  set_property(TEST test_witness test_async_failover test_lease_witness test_afr_r33_proc test_control test_health test_primary_lease
               test_health_baseline test_gauges_admin test_ckpt_cli test_default_shards test_cluster_shards
               test_listen_exposure test_startup_errors test_lease_blocks test_lease_growth test_retry_refund test_transfer_room test_fail_closed test_s1 test_baseline_retry test_sync_readiness
               test_baseline_move test_xnode_proc test_baseline_ha test_ready_order test_ckpt_failover test_paxos_ballots test_two_copy test_empty_primary
               test_witness_hardening test_index_wire test_system_objects test_moves test_net_bench_rate
               test_standby_term_pair test_net_bench_verify APPEND PROPERTY LABELS tls_suite)
endif()

add_executable(baseline_server bench/baseline_server.cpp)
target_link_libraries(baseline_server PRIVATE snc_core)

add_executable(role_power_loss bench/durability/role_power_loss.cpp)
target_link_libraries(role_power_loss PRIVATE snc_core)
add_executable(net_bench bench/net_bench.cpp)
target_link_libraries(net_bench PRIVATE snc_core)
add_executable(resp_bench bench/resp_bench.cpp)
target_include_directories(resp_bench PRIVATE ${CMAKE_SOURCE_DIR}/include)
find_package(PkgConfig QUIET)
if(PkgConfig_FOUND)
  pkg_check_modules(LIBPQ QUIET IMPORTED_TARGET libpq)
endif()
if(LIBPQ_FOUND)
  target_link_libraries(resp_bench PRIVATE PkgConfig::LIBPQ)
  target_compile_definitions(resp_bench PRIVATE SNC_LIBPQ)
endif()

# The lab's load and checker (docs/REAL_MACHINES.md).
add_executable(stage_stall bench/stage_stall.cpp)
target_link_libraries(stage_stall PRIVATE snc_core)

add_executable(snc_load bench/snc_load.cpp)
target_link_libraries(snc_load PRIVATE snc_core)

# Checkpoint walk cost, for the S2 pacing defaults (docs/S2_PACING.md 5).
add_executable(ckpt_walk_cost bench/ckpt_walk_cost.cpp)
target_link_libraries(ckpt_walk_cost PRIVATE snc_core)
# S3-D writeback micro-characterization (docs/S3D_WRITEBACK.md).
add_executable(ckpt_writeback_char bench/ckpt_writeback_char.cpp)
target_link_libraries(ckpt_writeback_char PRIVATE Threads::Threads)
# The C++ side of the cross-engine file check (rust/tests/cross_engine.rs).
add_executable(xengine tests/xengine.cpp)
target_link_libraries(xengine PRIVATE snc_core)
add_executable(ring_script tests/ring_script.cpp)  # C++ side of rust/tests/ring.rs
target_link_libraries(ring_script PRIVATE snc_core)
