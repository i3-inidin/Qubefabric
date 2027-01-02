//! What `qf help` shows.

/// All commands with their effect.
pub const HELP: &str = "\
Qubefabric prototype. Not released for operation, do not use real data.

Sign in:
  qf account key <file>           create your personal key with a passphrase
  qf login <account> --key <file> sign in
  qf whoami                       show your account and your roles
  qf role activate <role> [--minutes <number>]
                                  activate a role, 60 minutes without a number
  qf role end [<role>]            end a role before its time, or all of them
  qf logout                       end the session and all roles

Look, always possible:
  qf server                       show the server and its protection
  qf update list                  show which updates are under way and what they
                                  wait for
  qf cube status <name>           show what the Cube is really doing
  qf cube manifest <name>         show the manifest of its latest run
  qf cube log <name> [--last <number>] [--find <text>]
                                  show what the Cube has written, 100 lines
                                  without a number, or only lines with this text
  qf cube run <name> [--seconds <number>] -- <command>
                                  run a command in the running Cube, 60 s at most
                                  without a number, role commands
  qf cube run <name> --cancel     end it
  qf cube commands <name>         show who has run what in it, and what it said
  qf cube limit <name> <why>      no new connections, role incidents
  qf cube separate <name> <why>   no connections at all
  qf cube isolate <name> <why>    the same, and freeze its program
  qf cube release <name>          take that back
  qf cube care <name>             weaknesses and newer versions of its image, and what
                                  happens by itself. To change that, role image-trust:
      --versions show|tell|install    newer versions of its image
      --severity low|medium|high|critical    which weaknesses matter
      --weakness off|tell|limit|separate|isolate    what happens then
      --behavior off|tell|limit|separate|isolate    if it does something strange
      --attack off|tell|limit|separate|isolate    if it then has such a weakness
                                  and can be reached from the internet
  qf cube newest <name>           install the newer version of its image
  qf cube known <name>            no more alerts about what was found, role incidents
  qf image check                  check the images of all Cubes now
      --daily <time>|off          do that every day, role image-trust
  qf image list                   list the images this server has fetched, and how
                                  far it is with the next one
  qf image suggest <digest>       show a manifest made from what a fetched image says
  qf image trusted                list the accepted image keys
  qf connection list              show which Cubes may reach each other
  qf connection log <name>        show which connections of a Cube were opened,
                                  ended and refused
  qf internet list                show what is allowed between Cubes and the
                                  internet
  qf internet log                 show which connections there were
  qf site list                    list the websites and their certificates
  qf kms status                   show whether the key management service answers
  qf kms certificate              show the certificate the KMS has to accept
  qf volume list                  list the volumes of all Cubes
  qf secret list                  list the names of all secrets
  qf backup list                  show when backups are made, and list them
  qf alert list                   show who is told when something is wrong
  qf order <name>                 show what became of an order
  qf audit [--last <number>]      show who did what, 20 entries without a number

Change, after a preview and your confirmation:
  qf cube start <name> --manifest <file> --images <folder>
                                  start a Cube, role operation
  qf cube stop <name>             ask it to stop and wait, role operation
  qf cube stop <name> --force     ask it, and end it when its time is up. Unsaved
                                  work is lost then,
                                  role forced-end
  qf cube update <name> --manifest <file> --images <folder>
                                  replace a running Cube by a new version. Nobody
                                  is cut off, role operation
  qf cube back <name>             return to the former version in the same way,
                                  role operation
  qf cube remove <name>           delete a stopped Cube with its volumes and
                                  permissions, role data-deletion
  qf secret set <name>            store a password or another secret for Cubes, it
                                  is asked for, role operation
  qf secret remove <name>         delete one that no Cube uses, role data-deletion
  qf server restart               stop all Cubes one after the other without
                                  cutting anybody off, and restart the server,
                                  role operation
  qf update cancel <cube>|--server
                                  break an update or the restart off,
                                  role operation
  qf update force <cube>|--server do not wait, but cut off who is still connected,
                                  role forced-end
  qf update continue <cube>|--server
                                  let it continue after the maintenance window,
                                  role operation
  qf window set <from>-<to> [--ask-at-end]
                                  let updates begin only at this time of day, for
                                  example 22:00-04:00. What has begun continues
                                  after that, unless you want to be asked,
                                  role operation
  qf window clear                 let them begin at any time, role operation
  qf storage set <folder>         choose the folder in which backups and logs get
                                  their places, best on another disk. What is
                                  missing is created, role operation
                                  name a partition with its full path, for
                                  example /mnt/qubefabric/backups
  qf storage list                 show disks, free parts of them and partitions,
                                  and what these are used for
  qf storage take <name>          give Qubefabric a free part, a partition or a
                                  whole disk from this list, role data-deletion
  qf storage return <device>      take it away again if no partition lies on it,
                                  role data-deletion
  qf partition create <name> --size <MiB> [--mirror] [--disk <disk>]...
                                  create a partition, with --mirror on two disks at
                                  once, role operation
  qf partition grow <name> --size <MiB>
                                  enlarge one while it is in use, role operation
  qf partition mirror <name>      keep it on a second disk as well, role operation
  qf partition repair <name>      make the lost side of a mirror anew,
                                  role operation
  qf partition delete <name>      delete one with its content, role data-deletion
  qf partition use <name>|--server --for cubes|machines|backups
                                  put new volumes of Cubes or of virtual machines,
                                  or backups there, role operation
  qf server look                  look for newer versions of Qubefabric and of the
                                  packages of the system, role operation
  qf server update <version>      build a newer version of Qubefabric that was found
                                  and use it, role operation
  qf server back                  return to the version before, role operation
  qf server packages              install the newer packages, role operation
  qf server cancel                end what is under way, role operation
  qf server daily --qubefabric off|show|tell --packages off|show|tell|install
                                  decide what happens with newer versions every
                                  day, role operation
  qf server firewall on [--from <network,network>] [--open <port,port>]
                                  only let in what Qubefabric and SSH need, and these
                                  ports. Only tried until you confirm it, role
                                  operation
  qf server firewall keep         confirm that you still get in, role operation
  qf server firewall off          role operation
  qf server harden --ssh-passwords refused|allowed --kernel strict|usual
                                  choose stricter settings, role operation
  qf backup set <name> [--at <time,time>] [--keep <number>]
           [--weeks <number>] [--months <number>]
                                  make a backup of all Cubes every day in a folder
                                  of this name there, at 02:30, and keep the
                                  latest 14 if you do not say otherwise. Also
                                  the last one of so many weeks and months,
                                  role operation
  qf backup scope <cube> everything|settings|nothing
                                  decide what of a Cube belongs into backups,
                                  role operation
  qf backup off                   make no more, role operation
  qf backup now                   make one now, role operation
  qf backup cancel                end what is under way, role operation
  qf backup restore <backup> [--cube <name>]
                                  bring a Cube back, or everything that is missing
                                  here, role data-deletion
  qf backup try <backup> <cube> --as <name>
                                  start a Cube from a backup next to the present
                                  one, without connections, role operation
  qf backup export <cube>         write a Cube into a folder for another server,
                                  protected with a passphrase, role keys
  qf backup import <export> --as <name>
                                  take one over, role image-trust
  qf backup delete-export <export>
                                  delete such a folder, role data-deletion
  qf alert set <https://...>      tell this web address when something is wrong,
                                  role operation
  qf alert set <smtps://...> --from <address> --to <address,address>
           [--account <name>]     the same by mail, role operation
  qf alert test                   send a message to see whether it arrives,
                                  role operation
  qf alert off                    tell nobody any more, role operation
  qf alert topics cubes,server    tell it only about some of: cubes, care, backup,
                                  internet, server. Or: everything
                                  With several receivers, add --name <name> to each of
                                  these commands
  qf alert rules [--disk <percent>] [--memory <percent>] [--processor <percent>]
                 [--cube-memory <percent>] [--after <minutes>] [--again <hours>]
                                  from when on something is a problem. What is missing
                                  gets the usual value, off is for not at all,
                                  role operation
  qf image fetch <name> [--account <name> --secret <secret>] [--offline]
                                  fetch an image, for example
                                  docker.io/library/nginx:1.29, and look at what
                                  is in it, role operation
  qf image cancel                 end that, role operation
  qf image accept <digest>        let a fetched image run here, role image-trust
  qf image remove <digest>        remove a fetched image, role operation
  qf image trust <public key>     accept images signed with this key,
                                  role image-trust
  qf image distrust <key name>    no longer accept them, role image-trust
  qf connection allow --from <name> --to <name> --port <number>
                                  let one Cube reach another one, encrypted,
                                  role connections
                                  For UDP, write the port like 53/udp
  qf connection withdraw --from <name> --to <name> --port <number>
                                  no longer allow it and cut off what is open,
                                  role connections
  qf internet allow <cube> [--to <target>]
                                  let a Cube reach the internet. A target is
                                  example.org, *.example.org, an address or a
                                  range of them, or * for everything, each with
                                  :port if needed, and with /udp for UDP. A
                                  private network is only reached with its
                                  addresses. Role internet
  qf internet withdraw <cube> [--to <target>]
                                  no longer allow it and cut off what is open,
                                  role internet
  qf internet limit --memory <MiB> --processor <percent>|none
                                  limit what the gateway to the internet may use,
                                  100 percent are one core, role internet
  qf internet restart             replace the gateway by a new one and cut off all
                                  its connections, role forced-end
  qf port open <port> --to <cube>:<port> [--proxy-protocol]
                                  lead everybody who connects to this port of the
                                  server to a Cube, for UDP with a port like
                                  53/udp, role internet
  qf port close <port>            close it and cut off its visitors, role internet
  qf site add <name> --to <cube>:<port> --automatic
                                  publish a website, role internet. The server
                                  fetches its certificate and renews it
  qf site add <name> --to <cube>:<port> --certificate <file> --key <file>
                                  the same with a certificate of your own
  qf site certificate <name> --automatic
                                  fetch its certificate now, role internet
  qf site certificate <name> --certificate <file> --key <file>
                                  replace its certificate, role internet
  qf site authority <https://...> [--certificate <file>]
                                  ask this authority for certificates instead of
                                  Let's Encrypt, role internet
  qf site change <name> [--to <cube>:<port>] [--paths /api=<cube>:<port>,...]
                 [--from <network,network>] [--login on|off] [--upload <MiB>|any]
                 [--answer <seconds>|any] [--silence <seconds>|any]
                 [--onward <name>|none] [--strict on|off]
                                  change only what is named, role internet
  qf site visitor <name> <visitor>
                                  let somebody in, asks for a password, role internet
  qf site visitor <name> <visitor> --remove
                                  do not let them in any more, role internet
  qf site remove <name>           end it, role internet
  qf address set <name>           open the web interface to the internet at
                                  https://<name>:7443, role internet. The server
                                  fetches the certificate and renews it
  qf address set <name> --certificate <file> --key <file>
                                  the same with a certificate of your own
  qf address clear                only reach it through a tunnel, role internet
  qf kms set --address <https://...> --certificate <file> --key <name>
      [--namespace <name>] [--sign-in <path>]
                                  connect the server to a KMS on another
                                  computer, role keys
  qf kms set --provider aws --region <region> --account <access key> --key <key>
                                  the same with AWS KMS
  qf kms set --provider azure --address <https://...> --tenant <tenant>
      --account <application> --key <name>
                                  the same with Azure Key Vault
  qf kms set --provider google --account-file <file> --key <key>
                                  the same with Google Cloud KMS
  qf kms set --provider ovh --address <https://...> --domain <ID>
      [--account <client ID>] --key <ID of the key>
                                  the same with OVHcloud KMS. Without an account,
                                  the token of a local user is asked for
  qf volume delete <cube> <name>  delete a volume with its data for good,
                                  role data-deletion
  qf volume move <cube> <name> --to <partition>|--server
                                  take the data of a stopped Cube to another
                                  partition, role operation
  qf log move --to <name>         move the logs to a folder of this name in the one
                                  for backups and logs, role logs
  qf log keep <days>              remove older entries of the audit every day, or:
                                  forever, role logs
  qf log forward <https://...> [--form otlp|lines] [--what audit,output] [--token]
                 [--account <name>] [--certificate <file>]
                                  send logs to another server, role logs
  qf log test                     send one entry there, role logs
  qf log forward off              send them no longer, role logs
  qf passkey add <name>           add a passkey for the web interface to your
                                  account, role accounts
  qf passkey remove <name>        no longer accept it, role accounts
  qf account add <name> --key <public key> --roles <role,role>
                                  let a further person sign in, role accounts
  qf account roles <name> <role,role>
                                  decide which roles they hold from now on, or
                                  none, role accounts
  qf account replace-key <public key>
                                  use another personal key for your own account,
                                  role accounts
  qf account remove <name>        no longer let them, role accounts
  qf assistant ask <question> [--cube <cube>] [--output]
                                  let a language model explain something. With
                                  --output, it may read what the Cube has written
  qf assistant answer             show its latest answer
  qf assistant forget             delete your questions and the answers
  qf assistant set --address <https://...> --model <name> [--own] [--certificate <file>]
                                  choose it. --own if you run it yourself, role logs
  qf assistant off                do without it, role logs
  qf external status              show the identity service and whom it lets in
  qf external set --issuer <https://...> --client <name there> [--minutes <n>]
                  [--scopes <scope,scope>] [--groups <field>] [--certificate <file>]
                  [--dated off]   let a service elsewhere vouch for people in the web
                                  interface, role accounts
  qf external group <group> --roles <role,role>
                                  let the members of a group in, role accounts
  qf external group <group> off   no longer let them in, role accounts
  qf external let-in <name there> --as <account> [--roles <role,role>]
                                  let one person in, role accounts
  qf external unlink <account>    no longer let the service open it, role accounts
  qf external off                 end all of it, role accounts

Without a server:
  qf image key <file>             create a key for signing images
  qf image sign <folder> --key <file> --source <where it comes from> [--offline]
                                  list its packages, ask osv.dev for their known
                                  weaknesses and accept it. Only names and versions
                                  of packages are sent, with --offline nothing
  qf version                      show the version

Exit codes: 0 done, 1 failed or refused, 2 wrong command, 3 not available yet,
4 the Cube is still running, 5 the order is still being carried out";
