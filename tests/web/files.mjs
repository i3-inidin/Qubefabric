// Reads Compose and Kubernetes files as the web interface does, without a browser.
// Needs nothing but Node.js: node tests/web/files.mjs

import { deepEqual, equal, match, ok, throws } from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";

const dist = "../../clients/web/dist";
// The scripts only need a page once they are used.
const { documents } = await import(`${dist}/yaml.js`);
const { fromCompose } = await import(`${dist}/compose.js`);
const { cron, fromKubernetes } = await import(`${dist}/kubernetes.js`);
const { LAYOUTS, typed } = await import(`${dist}/keyboard.js`);

// The web service only serves what it knows.
const served = readFileSync(new URL("../../apps/web/src/files.rs", import.meta.url), "utf8").split("\n");
for (const folder of ["dist", "public"]) {
  for (const name of readdirSync(new URL(`../../clients/web/${folder}`, import.meta.url))) {
    const path = name === "index.html" ? "/" : `/${name}`;
    const mapped = (line) => line.includes(`"${path}",`) && line.includes(`"${folder}/${name}"`);
    ok(served.some(mapped), `${folder}/${name} is not served at ${path} in files.rs`);
  }
}

const notes = (line) => line.notes.join("\n");

// The notation itself.
deepEqual(
  documents(`
# a comment
a: 1.10
"b c": 'it''s'   # another one
list:
- one
- two: 2
  three: "x\\ty: z"
-   - inner
    - "#no comment"
empty:
flow: [a, "b, c", {d: e, f: [g]}, ]
long: {
  x: y,
  z: http://host:80/#part
}
text: |
  first
    second

  third
folded: >-
  one
  line

  next
last: |+
  kept

---
second: yes
`),
  [
    {
      a: "1.10",
      "b c": "it's",
      list: ["one", { two: "2", three: "x\ty: z" }, ["inner", "#no comment"]],
      empty: null,
      flow: ["a", "b, c", { d: "e", f: ["g"] }],
      long: { x: "y", z: "http://host:80/#part" },
      text: "first\n  second\n\nthird\n",
      folded: "one line\nnext",
      last: "kept\n\n",
    },
    { second: "yes" },
  ],
);
deepEqual(documents('{"kind": "List", "items": [1]}'), [{ kind: "List", items: [1] }]);
for (const wrong of ["a: 1\n   b: 2", "a: [1, 2", 'a: "b', "a: *unknown", "a:\n\tb: 1", "a: !tag b"]) {
  throws(() => documents(wrong), /Line \d/, wrong);
}

// A usual Compose file.
const [db, web, built] = fromCompose(
  documents(`
version: "3.8"
x-common: &common
  restart: unless-stopped
  environment: &env
    TZ: Europe/Berlin
services:
  db:
    <<: *common
    image: postgres:\${PG_VERSION:-18}
    environment:
      <<: *env
      POSTGRES_PASSWORD: \${DB_PASSWORD}
    volumes:
      - db-data:/var/lib/postgresql/data
      - ./init.sql:/docker-entrypoint-initdb.d/init.sql:ro
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U $\${POSTGRES_USER}"]
      interval: 10s
      timeout: 5s
      retries: 5
      start_period: 1m30s
    deploy:
      resources:
        limits: {cpus: "0.5", memory: 1.5G}
  My_App:
    image: ghcr.io/example/app:1
    command: serve --name "my app"
    depends_on:
      db:
        condition: service_healthy
    ports: ["8080:80", {target: 443, published: 8443}]
    env_file: app.env
    environment:
      - MODE=production
      - TOKEN
    tmpfs: /tmp
    volumes:
      - type: bind
        source: ./conf/app.conf
        target: /etc/app.conf
      - /srv/files:/files
      - /var/run/docker.sock:/var/run/docker.sock
    secrets: [api_key]
    configs:
      - source: motd
        target: /etc/motd
    cap_add: [NET_ADMIN]
    restart: "no"
  tool:
    build: .
configs:
  motd:
    content: |
      hello
`)[0],
  {
    ".env": { content: "DB_PASSWORD='secret'\n#X=1\n" },
    "app.env": { content: '# a comment\nCOLOR="blue"\n' },
    "app.conf": { content: "AAE=", base64: true },
  },
);
equal(db.name, "db");
equal(db.image, "postgres:18");
deepEqual(db.environment, { POSTGRES_PASSWORD: "secret", TZ: "Europe/Berlin" });
deepEqual(db.folders, ["/var/lib/postgresql/data"]);
match(notes(db), /needs the file init\.sql at \/docker-entrypoint-initdb\.d\/init\.sql/);
deepEqual(db.health, {
  command: ["/bin/sh", "-c", "pg_isready -U ${POSTGRES_USER}"],
  everySeconds: 10,
  timeoutSeconds: 5,
  failures: 5,
  startSeconds: 90,
});
equal(db.memoryMib, 1536);
equal(db.cpuPercent, 50);
equal(db.restart, undefined);

equal(web.name, "my-app");
deepEqual(web.words, ["serve", "--name", "my app"]);
deepEqual(web.needs, ["db"]);
deepEqual(web.environment, { COLOR: "blue", MODE: "production" });
deepEqual(web.folders, ["/files"]);
deepEqual(web.temporary, ["/tmp"]);
deepEqual(web.files, [
  { path: "/etc/app.conf", content: "AAE=", base64: true },
  { path: "/etc/motd", content: "hello\n" },
]);
deepEqual(web.secrets, [{ name: "api-key" }]);
equal(web.restart, false);
for (const part of ["8080:80, 8443:443", "variable TOKEN", "control Docker", "secret api-key", "cap_add"]) {
  match(notes(web), new RegExp(part));
}
equal(built.image, "");
match(notes(built), /built from sources/);

// A usual set of Kubernetes files.
const [site, clean] = fromKubernetes(
  documents(`
apiVersion: v1
kind: ConfigMap
metadata: {name: site}
data:
  LEVEL: info
  nginx.conf: |
    listen 80;
---
apiVersion: v1
kind: Service
metadata: {name: site}
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: site
spec:
  replicas: 3
  template:
    spec:
      securityContext: {runAsUser: 101}
      containers:
      - name: nginx
        image: nginx:1
        args: ["-g", "daemon off;"]
        ports:
        - {name: http, containerPort: 8080}
        env:
        - name: LEVEL
          valueFrom: {configMapKeyRef: {name: site, key: LEVEL}}
        - name: PASSWORD
          valueFrom:
            secretKeyRef: {name: site-db, key: password}
        resources:
          limits: {cpu: 250m, memory: 128Mi}
        livenessProbe:
          httpGet: {path: /health, port: http}
          periodSeconds: 20
        volumeMounts:
        - {name: config, mountPath: /etc/nginx/nginx.conf, subPath: nginx.conf}
        - {name: data, mountPath: /data}
        - {name: tmp, mountPath: /tmp}
      volumes:
      - name: config
        configMap: {name: site}
      - name: data
        persistentVolumeClaim: {claimName: site}
      - name: tmp
        emptyDir: {}
---
apiVersion: batch/v1
kind: CronJob
metadata: {name: clean}
spec:
  schedule: "30 2 * * 1-5"
  jobTemplate:
    spec:
      template:
        spec:
          containers:
          - {name: clean, image: busybox, command: [sh, -c, "echo hi"]}
`),
);
equal(site.image, "nginx:1");
equal(site.user, "101");
deepEqual(site.words, ["-g", "daemon off;"]);
deepEqual(site.environment, { LEVEL: "info" });
deepEqual(site.secrets, [{ name: "site-db-password", variable: "PASSWORD" }]);
deepEqual(site.files, [{ path: "/etc/nginx/nginx.conf", content: "listen 80;\n" }]);
deepEqual(site.folders, ["/data"]);
deepEqual(site.temporary, ["/tmp"]);
equal(site.memoryMib, 128);
equal(site.cpuPercent, 25);
deepEqual(site.health, {
  port: 8080,
  path: "/health",
  everySeconds: 20,
  timeoutSeconds: 1,
  failures: 3,
  startSeconds: 60,
  restart: true,
});
match(notes(site), /runs once here/);
equal(clean.entrypoint, "sh");
deepEqual(clean.words, ["-c", "echo hi"]);
deepEqual(clean.schedule, { at: ["02:30"], days: ["mon", "tue", "wed", "thu", "fri"] });

deepEqual(cron("*/15 * * * *"), { everyMinutes: 15 });
deepEqual(cron("0 */6 * * *"), { everyMinutes: 360 });
deepEqual(cron("@hourly"), { everyMinutes: 60 });
deepEqual(cron("0,30 8 * * sun"), { at: ["08:00", "08:30"], days: ["sun"] });
for (const text of ["*/7 * * * *", "0 0 1 * *", "0 0 * * 9", "5 * * * *", "nonsense"]) {
  equal(cron(text), undefined, text);
}

// What is pressed in a virtual machine for a text.
const pressed = (words, layout, held) => {
  const acts = typed(words, layout, held);
  const open = new Set();
  const names = [];
  for (const { key, down } of acts) {
    if (down) {
      ok(!open.has(key), `${key} is pressed twice`);
      names.push([...open, key].join("+"));
      open.add(key);
    } else ok(open.delete(key), `${key} was not pressed`);
  }
  equal(open.size, 0, "something stays pressed");
  // Without those that only hold another one.
  return names.filter((name, place) => !names[place + 1]?.startsWith(`${name}+`)).join(" ");
};
for (const [key, { lines }] of Object.entries(LAYOUTS)) {
  for (const line of lines) deepEqual(line.map((part) => [...part].length), [13, 12, 12, 11], key);
}
equal(pressed("zY?\n", "us"), "z shift+y shift+slash ret");
equal(pressed("zY?ß@ä", "de"), "y shift+z shift+minus minus alt_r+q apostrophe");
equal(pressed("^é ", "de"), "grave_accent spc equal e spc");
equal(pressed("1a^ê", "fr"), "shift+1 q alt_r+9 bracket_left e");
equal(pressed("Ł", "pl"), "shift+alt_r+l");
equal(pressed("c", "us", ["ctrl"]), "ctrl+c");
for (const key of Object.keys(LAYOUTS)) {
  // What commands and passwords consist of can be typed with each of them.
  const all = Array.from({ length: 95 }, (_, place) => String.fromCharCode(32 + place)).join("");
  ok(typed(all, key).length > 0, key);
}
throws(() => typed("ß", "us"), /There is no key for ß/);

console.log("files of Compose and Kubernetes are read correctly, and keyboards are complete");
