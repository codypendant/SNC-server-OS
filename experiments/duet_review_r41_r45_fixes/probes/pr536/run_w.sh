P=38411
/home/user/b490/snc_witness --port $P --state /home/user/probe536/w/s --new-state 1 --id 0 \
  --peers w0@127.0.0.1:$P,w1@127.0.0.2:38412,w2@127.0.0.3:38413 --tls-dir /home/user/probe536/ca/w0 --cluster-name lab
