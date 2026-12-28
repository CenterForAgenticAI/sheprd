//! The command line's help text, `sheprd-remote-control --help`.

pub const USAGE: &str = "\
Usage: sheprd-remote-control serve --state-dir DIR [options]
       sheprd-remote-control enroll [--state-dir DIR] < REQUEST.json
       sheprd-remote-control revoke --device ID [--state-dir DIR]
       sheprd-remote-control relay-enroll [--state-dir DIR] < REQUEST.json
       sheprd-remote-control relay-info [--state-dir DIR]
       sheprd-remote-control push-status [--state-dir DIR]
       sheprd-remote-control pull-requests [--state-dir DIR]
       sheprd-remote-control call NAME < REQUEST.json
       sheprd-remote-control share [--state-dir DIR] < REQUEST.json
       sheprd-remote-control share-open < LINK
       sheprd-remote-control secret exec [--state-dir DIR] -- COMMAND [ARGS...]
       sheprd-remote-control secret list [--json] [--state-dir DIR]
       sheprd-remote-control secret log [--from PHONE] [--since TIME] [--json] [--state-dir DIR]
       sheprd-remote-control presence --device ID --near|--away [--state-dir DIR]
       sheprd-remote-control labels [list|add TAG|rename OLD NEW|remove TAG] [--worktree] [--pane ID | --workspace ID] [--json]
       sheprd-remote-control tags [--offer] [--state-dir DIR] [< TAGS.json]
       sheprd-remote-control shortcuts [--offer] [--state-dir DIR] [< SHORTCUTS.json]
       sheprd-remote-control favorites [--offer] [--state-dir DIR] [< CHANGE.json]
       sheprd-remote-control read [--offer] [--state-dir DIR] [< CHANGE.json]
       sheprd-remote-control rows [--state-dir DIR]
       sheprd-remote-control relays [--offer] [--state-dir DIR] [< RELAYS.json]
       sheprd-remote-control fleet apply [--state-dir DIR] < APPLY.json
       sheprd-remote-control fleet bundle --fleet ID [--auto] [--state-dir DIR]
       sheprd-remote-control fleet intro [--state-dir DIR]
       sheprd-remote-control fleet scrub [--state-dir DIR]
       sheprd-remote-control fleet status [--state-dir DIR]
       sheprd-remote-control fleet admit [--state-dir DIR] < ADMISSION.json
       sheprd-remote-control fleet checkpoint [--state-dir DIR]
       sheprd-remote-control desktop-pair --name NAME [--link] [--state-dir DIR]
       sheprd-remote-control desktop-keys [--state-dir DIR]
       sheprd-remote-control desktop-save [--state-dir DIR] < ENROLLED.json
       sheprd-remote-control desktop-enroll [--state-dir DIR] < REQUEST.json
       sheprd-remote-control relay-connect [--state-dir DIR] HOST
       sheprd-remote-control relay-broker [--state-dir DIR]
       sheprd-remote-control signing-key
       sheprd-remote-control -Y ... (Git's gpg.ssh.program in Sheprd's chats)

Serves this computer's Herdr chats to paired phones over HTTPS. Sheprd
starts it when Remote control is on.

Options:
  --state-dir DIR          Where keys, devices, and certificates live (required)
  --port N                 HTTPS port (default 7443)
  --name NAME              The name paired phones show for this computer
                           (default: its host name)
  --exit-with-parent       Stop once the process that started the daemon is
                           gone (Unix), as an app's own child should
  --demo                   Demo mode: never run host commands, clone or change
                           Git repositories, or touch SSH or GitHub sign-ins
  --bind all|ADDRESS       Listen on every interface (default) or one address
  --cert FILE --key FILE   Use this certificate chain and key instead of the
                           daemon's own certificate authority
  --herdr-socket PATH      The Herdr daemon's client socket (default: discovered);
                           other running Herdr sessions are followed too
  --core-socket PATH --core-session NAME
                           The desktop core endpoint (default: discovered)
  --chat-dir DIR           Where chat sockets live (default: discovered)
  --github-cli             Read PRs/checks/logs using this host's gh sign-in;
                           permits paired phones to read accessible repositories
  --github-publish         Allow paired phones to push and open GitHub.com PRs
                           with this computer’s gh account (off by default)
  --github-host HOST       Count HOST as a GitHub Enterprise Server host for
                           phones, besides those gh is signed in to; repeatable
  --wsl-catalog FILE       The saved WSL distributions (default: discovered)
  --privacy generic|excerpt
                           Whether notifications may quote the chat (default excerpt)
  --live-activities detailed|generic
                           Whether Live Activities name the chat and its step
                           (default detailed)
  --device-idle-days N     Forget devices unseen this long, 0 for never
                           (default 30)
  --no-push-relay          Never send iPhone pushes through the Sheprd push
                           relay (push.sheprd.org), the only way they leave
                           this computer. By default alerts and Live
                           Activities go sealed through it, to phones that
                           opted in. --push-relay is accepted as the default
  --relay URL              Listen on this relay too, so paired phones reach
                           this computer from any network; repeatable
  --relay-name NAME        What the --relay before it is called, such as fra3
  --relay-description TEXT A line about the --relay before it, such as
                           not for public use
  --relay-tag TAG          A tag for the --relay before it; repeatable
  --relay-pin PIN          Trust only this QUIC certificate on the --relay
                           before it: its SHA-256 in base64url, as Sheprd's
                           signed relay list gives it
  --web-share              Serve the web app at a public HTTPS address under
                           the first relay's web zone, with a certificate
                           from Let's Encrypt that only this computer holds
  --acme-directory URL     Get web share certificates from this ACME
                           directory instead, such as Let's Encrypt staging
  --acme-root FILE         Trust that directory's HTTPS with this PEM root,
                           for a private ACME CA
  --webhooks               Take webhooks through the first relay and hand
                           them to the automation daemon: at a second public
                           HTTPS address under the relay's web zone, with the
                           same certificate, or else at the relay's own name,
                           where the relay can read them
  --hooks-socket PATH      The automation daemon's webhook socket, when not
                           where it keeps it
  --no-bonjour             Do not advertise over Bonjour; phones then pair
                           by QR code only (on macOS, Sheprd advertises
                           while its pairing dialog is open instead)
  -h, --help               Show this help
  -V, --version            Show the version

enroll and revoke are what Sheprd on another computer runs here over SSH,
so a phone paired there also reaches this computer. enroll starts the
daemon when it does not run and prints this computer's answer as JSON.
relay-enroll keeps a phone's relay keys, signed with its own key here, so
the phone reaches this computer through its relays, and prints the outcome
as JSON; it needs the daemon running.
push-status prints how the daemon running here sends iPhone pushes, as
JSON (its mode, and how the last alert and Live Activity push went), so
Sheprd on another computer can show it; it prints nothing when no daemon
answers.
pull-requests prints the pull request badges the daemon running here
shows phones, as JSON, so Sheprd on another computer shows this computer's
workspaces' pull requests as read with this computer's own accounts; it
prints nothing when no daemon answers.
call runs one operation for Sheprd on another computer, such as
checkpoint.list: its request as JSON on standard input, and on standard
output {\"ok\": ANSWER} or {\"refused\": {\"kind\", \"message\"}}.
call capabilities lists the operations this build knows.
secret exec runs COMMAND with this computer's vault environment. list and log
show metadata only and exit 4 for no matches. PHONE is a device ID and TIME
is an inclusive lower bound in Unix seconds.

share-open reads a share link on stdin, never from the command line, as
its #fragment is the secret, and fetches that shared session as its
browser viewer does, with no daemon running. It prints one JSON object,
{\"version\":1,\"relay\",\"mode\":\"live\"|\"static\",\"transcript\"}, with a live
share's older messages before its current view, within 30 seconds, 4 MiB,
and 5000 messages. Exit codes: 2 not a share link, 3 the share ended,
4 it expired, 5 offline, 6 it needs a newer version, 1 anything else.
presence --near marks a phone near Sheprd on another computer, so the
daemon here holds its alerts too until presence --away, or until two
minutes pass without another --near; Sheprd there runs it over SSH.
relays --offer takes {\"source\", \"relays\"}, the relays Sheprd on
another computer listens on, replacing what that computer shared before:
the daemon listens on them too, beside its own [remote] relays.
desktop-pair adds a nearby Sheprd that is on another network: Sheprd
runs it and carries its Bluetooth frames as JSON lines on stdio. The
other computer is then reached through its relays, and relay-connect is
the ProxyCommand ssh runs for it; for d-ID.sheprd.invalid it carries the
same tunnel straight to that computer on the local network instead. With --link, it adds a Sheprd on any
network from a pairing link that computer's Pair device copied, read as
the first JSON line on stdin, never from the command line.
fleet apply and fleet bundle are the fleet's halves Sheprd on another
computer runs here over SSH: apply takes signed fleet operations and
prints what this computer holds that the caller lacks; bundle prints this
computer's keys, signed, for the member about to admit it; intro prints
this computer as a host, signed by its certificate authority, for a
member about to share it; scrub forgets the fleet here, with the
authorized_keys lines and relay records it wrote, without signing
anything: for a computer the fleet removed, or a fleet that is gone.
status prints the fleet this computer is in, and admit admits the
computer whose signed bundle it reads, for a computer in no fleet whose
Sheprd reaches this one over SSH and joins its fleet.
Their state directory defaults to the one Sheprd on this computer uses.
";
