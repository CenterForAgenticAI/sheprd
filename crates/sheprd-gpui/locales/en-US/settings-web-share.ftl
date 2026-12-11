# Settings > Remote control: the web share (`[remote] web_share`), this
# computer's web app at a public HTTPS address under its first relay's web
# zone. The relay routes browsers to it but never holds its certificate.

settings-web-share-title = Web share
settings-web-share-description = Open this computer's web app from any browser at a public HTTPS address, through the first relay.
settings-web-share-note = Serves the web app at a public address under the first relay's web zone, with a Let's Encrypt certificate only this computer holds. Browsers still pair with a code you approve here.
# How it stands, under the switch.
settings-web-share-off = Off
settings-web-share-not-running = Starts with remote control.
settings-web-share-waiting = Waiting for the first relay.
# $relay is the relay's address.
settings-web-share-no-zone = { $relay } offers no web shares.
# $url is the share's address.
settings-web-share-issuing = Getting a certificate for { $url }
settings-web-share-ready = { $url }
# $url is the share's address; $warning is a Certificate Transparency warning.
settings-web-share-ready-warning = { $url } — warning: { $warning }
# $error says what went wrong.
settings-web-share-failed = Could not get a certificate: { $error }
settings-web-share-copy = Copy address
