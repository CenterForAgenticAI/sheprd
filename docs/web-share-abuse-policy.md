# Abuse and takedown policy (draft)

**Draft for the maintainer to approve.** Nothing here is in force. Text in
`<ANGLE BRACKETS>` is a placeholder to fill in. The first part is meant for
the page at `https://sheprd-relay.dev/abuse`, the second for whoever runs
the relays. The steps that put both in place are in the
[runbook](web-share-runbook.md).

## Public page

### What sheprd-relay.dev is

Sheprd is an app for running coding agents on your own computers. Names such
as `SHARE.HOST.REGION.sheprd-relay.dev` reach a server that one Sheprd user
runs on their own computer, through a relay that Sheprd operates. Each
16-character `HOST` label belongs to one computer.

The relay passes encrypted traffic between a visitor and that computer. It
does not host the content, cannot read it, and cannot remove one page. It
can stop every name under one `HOST` label.

### Reporting abuse

Email **abuse@sheprd-relay.dev** `<CONFIRM THE MAILBOX WORKS>` with:

- the full address, including the `HOST` label;
- when you saw it, with the time zone;
- what it does (phishing, malware, and so on) and, for phishing, which
  service it imitates;
- a screenshot or email headers if you have them. Please do not send
  malware, passwords, or other people's personal data.

For a security problem in Sheprd or the relay itself, write to
**security@sheprd-relay.dev** `<CONFIRM THE MAILBOX WORKS>` or use
<https://github.com/sheprd-labs/sheprd/security/advisories/new>.

If someone is in immediate danger, contact local emergency services first.

### What is not allowed

- Phishing, impersonation, and pages that collect credentials by deceit.
- Malware, its delivery, and command and control.
- Child sexual abuse material, and content that threatens or endangers
  people.
- Attacks on others: scanning, denial of service, spam.
- Content that is illegal under `<GOVERNING LAW>`, or that infringes
  someone's rights.
- Evading a takedown.

### What we do

| Report | Aim | Action |
| --- | --- | --- |
| Child sexual abuse material, threat to life | As soon as it is read, within `<24 HOURS>` | Host turned off, reported to `<THE AUTHORITY WE REPORT TO>` |
| Phishing, malware, attacks | Within `<1 WORKING DAY>` | Host turned off if the report holds up |
| Copyright and other legal claims | Within `<5 WORKING DAYS>` | Reviewed; host turned off if the claim is valid |
| Anything else | Within `<5 WORKING DAYS>` | Answered |

Sheprd is a small project without a round-the-clock team. These are aims, not
guarantees.

Turning a host off stops all of its public addresses on that relay,
including ones the report does not mention, because the relay cannot tell
its pages apart. It does not stop the owner's own paired devices.

### Appeals

If your address was turned off, write to **abuse@sheprd-relay.dev** with the
`HOST` label. Someone will look again within `<5 WORKING DAYS>`. We cannot
warn you first: we do not know who runs a host, and the relay keeps no
account or contact for it.

### What we can and cannot provide

The relays keep no logs of visitors, pages, or which address runs a host. We
cannot read, preserve, or hand over content. We answer valid legal requests
with what exists, which is usually the `HOST` label and when we turned it
off. Legal requests: `<LEGAL CONTACT>`.

Operator: `<NAME OR LEGAL ENTITY, AND ADDRESS IF THE LAW REQUIRES ONE>`.
Last changed: `<DATE>`.

## For the operator

### Handling a report

1. **Acknowledge** it, and open an entry in `<PRIVATE LOG OF REPORTS>`: the
   date, the host label, the kind, the decision. Keep reporters' details out
   of Git and out of the block file.
2. **Check it safely.** Do not open the address in your own browser. Use a
   disposable machine or a service such as urlscan.io (its public scans
   publish the address). Never open or copy suspected child sexual abuse
   material: turn the host off on the report alone and pass it on.
3. **Decide.** Phishing that is visible, or a listing by a known blocklist,
   is enough. When unsure and the harm would be serious, turn it off first
   and review after.
4. **Turn it off** on the relay its name gives (`REGION`), with the
   [runbook's takedown](web-share-runbook.md#taking-a-host-down). It applies
   within 30 seconds and drops no one else.
5. **Confirm** that the name fails, then answer the reporter.
6. **Ask blocklists to clear the name**, once the host is off, if they list
   the parent domain.

### Limits of a takedown

- **A new key is a new host.** A person can make another key and get another
  label on an open relay. The limit is a quarter of
  `RELAY_MAX_WEB_HOSTS` and `RELAY_MAX_ACME_HOSTS_PER_WEEK` per address.
- **The label does not lead to an address.** Logs, metrics, and the
  dashboard deliberately do not tie them together. Ban an address
  (`bans/list`) only when the report shows it some other way.
- **The certificate stays valid** until it expires. It is useless while the
  relay sends no one to the host.
- **A label is per relay.** The same computer has another label on another
  relay, which a report about the first does not reveal.
- **If one relay is overrun**, turn web shares off there
  ([rollback](web-share-runbook.md#turning-web-shares-off)). Paired devices
  keep working after the restart.

### Keeping it honest

- Lift a block when an appeal holds up: delete the line.
- Review the block file every `<3 MONTHS>`.
- Read both mailboxes at least every `<2 DAYS>`. The Public Suffix List
  project requires an answer within 30 days, or the entry may be removed.
