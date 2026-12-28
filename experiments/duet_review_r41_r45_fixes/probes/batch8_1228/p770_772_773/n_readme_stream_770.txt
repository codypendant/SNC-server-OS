create status 0
cxx: RAN without s001 (exit 0) wal: s000 s001 
create status 0
rs: REFUSED exit 1 : snc_rs_server: open: Unsupported("WAL stream s001 is missing: lost, or this space was written with fewer than 2 shards (changing that needs checkpoints, a later slice)")
