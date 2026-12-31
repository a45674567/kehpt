# Exchange edits over a private network

Studio can transfer one assigned file between two Linux computers using mutual TLS. Each endpoint verifies the other endpoint's certificate. The coordinator then checks the editor's ticket to decide which file and revision the request can access. The list stays portable. Opening or verifying an exported `Project.ml` needs neither a certificate nor a coordinator.

For same-machine work, existing commands still use HTTP on `127.0.0.1`. For a private network, set both `--host` and `--tls-dir` on every connected command. Use the coordinator's exact private IPv4 address at both ends. An incorrect address, missing credentials or failed TLS handshake stops the exchange. The client never retries with plaintext. The browser review listener is separate and unchanged.

## Prepare two identities

Use your own dedicated certificate authority for the pilot. Restrict the coordinator port to approved computers on an isolated network. Keep each credential directory outside project packages, repositories, shared storage and vault backups. Use separate keys on each machine.

| File in the private directory | Coordinator | Editor |
|---|---|---|
| `ca.pem` | Trusted issuer of editor certificates | Trusted issuer of coordinator certificates |
| `cert.pem` | Server certificate and any intermediate chain. Include the coordinator IPv4 address as an IP subject alternative name and allow server authentication | Client certificate and any intermediate chain allowing client authentication |
| `key.pem` | Matching coordinator private key | Matching editor private key |

Use PEM files owned by the account running Studio. Set the directory to mode 0700 and the private key to 0600. Use ordinary files without symlinks or group or other write access. The Rust implementation requires all three files to have a single link and limits each to 1 MiB. This pilot expects a key that loads without an interactive password. Keep issuer private keys off both endpoints. Verify the trust roots independently and check system clocks before starting.

The two certificate checks establish membership in the configured trust domain. The bearer ticket still controls the assignment and is transferable to another party holding an accepted client certificate. Studio does not bind a ticket to an individual certificate. Revoke the ticket immediately if it is exposed. A revoked ticket cannot be used with an otherwise valid certificate. For a lost device, disable its assignments and rotate the relevant trust material before restarting. This pilot has no automatic certificate revocation checks, renewal or device enrolment.

## Run a transfer

Build `cargo build --locked --release -p kehpt-studio` on each Linux computer or substitute the path to the installed executable. Start with a published project and an active editor as described in [the assignment guide](OML-SYNC.md#try-a-manual-exchange). Issue the ticket on the coordinator with the project's actual current revision and declared path. Here the example caps the edited recording at 512 MiB.

```sh
target/release/kehpt-studio --vault "$HUB" sync issue "$REV" data/Take.wav \
  "$PRIVATE/assignment.json" --editor editor-a --ttl 3600 --media-limit 536870912
target/release/kehpt-studio --vault "$HUB" sync serve \
  --host 10.77.0.1 --port 8766 --tls-dir "$HOME/.config/kehpt/coordinator"
```

Replace the example address with the address assigned to the coordinator. Direct connections support the private ranges 10.0.0.0/8, 172.16.0.0/12 and 192.168.0.0/16. Studio rejects public addresses, wildcard binds and hostnames. The default loopback address also accepts TLS for local testing.

Deliver the ticket separately through an authenticated private channel. Keep the editor's copy owned by the editor with mode 0600. On the editor computer, use a separate private vault and work directory. Substitute the actual address used above.

```sh
editor() {
  target/release/kehpt-studio --vault "$EDITOR_VAULT" sync "$@"
}
remote_edit() {
  editor "$@" --host 10.77.0.1 --port 8766 --tls-dir "$HOME/.config/kehpt/editor"
}
remote_edit fetch "$TICKET" "$WORK/Take.wav"
```

Save the changed version as `Revised.wav` using the same media type and dependencies. Queue while offline. On reconnect, submit and check the resulting receipt.

```sh
editor queue "$TICKET" "$WORK/Revised.wav"
remote_edit push "$TICKET"
remote_edit status "$TICKET"
```

The TLS options apply only to serve, fetch, push and status. Paths and network settings come from the operator. A ticket cannot select where the client connects. Queue, export and list stay local. See [resumable blocks](OML-MEDIA-SYNC.md) for storage requirements and [the recovery checklist](OML-RECOVERY.md) for interrupted saves.

| Symptom | What to inspect |
|---|---|
| Secure sync failed | Reachability, certificate lifetimes, client and server purposes, configured issuers and the server IP in its certificate. Keep verification enabled. |
| HTTP 403 | Ticket ID, expiry, revocation, editor account and current access rules. A successful handshake alone grants no file access. |
| HTTP 507 or lost response | Preserve the draft and query status. After freeing space, repeat the same push. |
| Conflict, exit 3 | The server kept a competing revision. Inspect both versions before moving the project head. |

## Reproduce the checks

With the [Studio dependencies](../../services/studio/README.md) and OpenSSL 3 installed, run from the repository root.

```sh
python3 -m unittest discover -s services/studio -p test_sync_transport.py -v
```

Run the [sync comparison](../RUST-PORT.md#compare-sync-implementations) to exercise the Rust listener and both mixed pairs with temporary certificates on loopback. The command above runs the Python reference. [Five transport tests](../../services/studio/test_sync_transport.py) exercise a real local TLS listener, CLI fetch and offline queueing, reconnect and replay, refusal of missing or foreign client certificates, issuer and server address checks, ticket denial and file permissions. The test helper generates temporary identities. It is for disposable fixtures only.

The earlier Python [two-guest exercise](OML-RECOVERY.md#two-guest-fault-drill) repeats the full-disk and four abrupt restart sequence over mutual TLS with a private virtual network. The editor uploaded one 4 MiB block. The [event log](OML-RECOVERY-CHECKS.json) records zero additional media bytes on retries. Both guests ran on the same physical host. A deployment with separate physical computers, managed certificates and a production network remains unqualified.
