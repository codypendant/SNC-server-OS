# Mutant: the mark is raised only for requests answered OK (AFR_LATE_COPY section 8, "raised only for accepted requests").
def rep(p, o, n):
    s = open(p).read(); assert s.count(o) == 1, (p, o, s.count(o)); open(p, "w").write(s.replace(o, n))
rep("src/core/shard.cpp", """bool Shard::newest_connection(const ObjectID& session, u64 conn) {
  auto it = session_conn_.find(session);
  if (it == session_conn_.end()) {""", """bool Shard::newest_connection(const ObjectID& session, u64 conn) {
  auto it = session_conn_.find(session);
  return it == session_conn_.end() || conn >= it->second;
}
bool Shard::raise_mark(const ObjectID& session, u64 conn) {
  auto it = session_conn_.find(session);
  if (it == session_conn_.end()) {""")
rep("src/core/shard.h", "  bool newest_connection(const ObjectID& session, u64 conn);", "  bool newest_connection(const ObjectID& session, u64 conn);\n  bool raise_mark(const ObjectID& session, u64 conn);")
rep("src/core/shard.cpp", "bool newest_connection(const ObjectID& session, u64 conn) { return tl_shard->newest_connection(session, conn); }",
    "bool newest_connection(const ObjectID& session, u64 conn) { return tl_shard->newest_connection(session, conn); }\nbool raise_mark(const ObjectID& session, u64 conn) { return tl_shard->raise_mark(session, conn); }")
rep("include/snc/snc.h", "bool newest_connection(const ObjectID& session, u64 conn);", "bool newest_connection(const ObjectID& session, u64 conn);\nbool raise_mark(const ObjectID& session, u64 conn);")
rep("src/net/server.cpp", "    bool sequenced;\n  };", "    bool sequenced;\n    ObjectID session;\n    u64 connno;\n  };")
rep("src/net/server.cpp", "  r->sequenced = !opts.session.is_null();\n", "  r->sequenced = !opts.session.is_null();\n  r->session = opts.session;\n  r->connno = ConnSet::number(c);\n")
rep("src/net/server.cpp", "  PerShard* ps = q->ps;\n  wire::RespHeader h = resp_header(q->req_id, r.status, r.id, r.result.len);",
    "  PerShard* ps = q->ps;\n  if (q->sequenced && r.status == Status::OK) raise_mark(q->session, q->connno);\n  wire::RespHeader h = resp_header(q->req_id, r.status, r.id, r.result.len);")
