import socket, sys

port = int(sys.argv[1])
token = sys.argv[2].encode()
log = sys.argv[3]


def note(line):
    with open(log, "a") as handle:
        handle.write(line + "\n")


srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
try:
    srv.bind(("127.0.0.1", port))
except OSError as error:
    note("bind_err=%s" % error)
    sys.exit(2)
srv.listen(1)
note("listen port=%d" % port)
srv.settimeout(90.0)
try:
    conn, addr = srv.accept()
except socket.timeout:
    note("accept_timeout")
    sys.exit(3)
note("accept peer=%s:%d" % addr)
conn.sendall(token)
note("sent=%d" % len(token))
conn.settimeout(10.0)
total = 0
try:
    while total < 15:
        data = conn.recv(4096)
        if not data:
            break
        total += len(data)
except socket.timeout:
    note("recv_timeout")
note("recv=%d" % total)
conn.close()
srv.close()
