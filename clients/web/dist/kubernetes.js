// What Kubernetes files say about their programs, as if each had a "docker run"
// line.
import { empty, list, map, word } from "./compose.js";
import { cubeName, mebibytes } from "./line.js";
const WORKLOADS = ["Pod", "Deployment", "StatefulSet", "DaemonSet", "ReplicaSet", "Job", "CronJob"];
/** Everything of this kind and name. */
function content(all, kind, name) {
    return all.find((one) => word(one.kind) === kind && word(map(one.metadata).name) === name);
}
/** One secret of Qubefabric for each entry of a Secret. */
function secretName(name, key) {
    return cubeName(`${name}-${key}`);
}
function use(line, name, key, variable) {
    const secret = secretName(name, key);
    line.secrets = [...(line.secrets ?? []), { name: secret, ...(variable ? { variable } : {}) }];
    line.notes.push(`Store the secret ${secret} first, on the page with its settings. It is ${key} of the Secret ${name}.`);
}
function variables(container, line, all) {
    for (const one of list(container.envFrom).map(map)) {
        const config = word(map(one.configMapRef).name);
        const secret = word(map(one.secretRef).name);
        const found = content(all, config ? "ConfigMap" : "Secret", config || secret);
        if (!found)
            line.notes.push(`${config || secret} is not part of this file. Add its variables yourself.`);
        for (const [name, value] of Object.entries(map(found?.data))) {
            if (config)
                line.environment[name] = word(value);
            else
                use(line, secret, name, name);
        }
        if (secret)
            for (const name of Object.keys(map(found?.stringData)))
                use(line, secret, name, name);
    }
    for (const one of list(container.env).map(map)) {
        const name = word(one.name);
        const from = map(one.valueFrom);
        const secret = map(from.secretKeyRef);
        const config = map(from.configMapKeyRef);
        if (word(secret.name))
            use(line, word(secret.name), word(secret.key), name);
        else if (word(config.name)) {
            const value = map(content(all, "ConfigMap", word(config.name))?.data)[word(config.key)];
            if (value === undefined)
                line.notes.push(`The file names no value for the variable ${name}.`);
            else
                line.environment[name] = word(value);
        }
        else if (one.valueFrom)
            line.notes.push(`The variable ${name} comes from Kubernetes itself and is missing.`);
        else
            line.environment[name] = word(one.value);
    }
}
/** Folders, and files out of a ConfigMap. */
function volumes(container, pod, kept, line, all) {
    const files = [];
    for (const one of list(container.volumeMounts).map(map)) {
        const path = word(one.mountPath).replace(/(.)\/+$/, "$1");
        const name = word(one.name);
        const source = list(pod.volumes).map(map).find((volume) => word(volume.name) === name) ?? {};
        const config = word(map(source.configMap).name);
        if (kept.includes(name) || source.persistentVolumeClaim !== undefined)
            line.folders.push(path);
        else if (source.emptyDir !== undefined)
            line.temporary = [...(line.temporary ?? []), path];
        else if (config) {
            const data = map(content(all, "ConfigMap", config)?.data);
            const part = word(one.subPath);
            const items = list(map(source.configMap).items).map(map);
            for (const [key, value] of Object.entries(data)) {
                const item = items.find((other) => word(other.key) === key);
                if (items.length && !item)
                    continue;
                const file = word(item?.path) || key;
                if (part && part !== file)
                    continue;
                files.push({ path: part ? path : `${path}/${file}`, content: word(value) });
            }
            if (!Object.keys(data).length)
                line.notes.push(`${config} with the files in ${path} is not part of this file.`);
        }
        else {
            line.notes.push(`What Kubernetes puts to ${path} is missing. Files can be added under Files, secrets under Secrets.`);
        }
    }
    if (files.length)
        line.files = files;
}
function check(container) {
    const live = map(container.livenessProbe);
    const probe = container.livenessProbe ? live : map(container.readinessProbe);
    const http = map(probe.httpGet);
    const named = word(http.port) || word(map(probe.tcpSocket).port);
    const ports = list(container.ports).map(map);
    const port = Number(named) || Number(word(ports.find((one) => word(one.name) === named)?.containerPort));
    const command = list(map(probe.exec).command).map(word);
    if (!port && !command.length)
        return undefined;
    const number = (name, usual) => Number(word(probe[name])) || usual;
    return {
        ...(port ? { port } : { command }),
        ...(probe.httpGet && port ? { path: word(http.path) || "/" } : {}),
        everySeconds: number("periodSeconds", 10),
        timeoutSeconds: number("timeoutSeconds", 1),
        failures: number("failureThreshold", 3),
        startSeconds: Math.max(60, number("initialDelaySeconds", 0)),
        // A failed liveness probe ends the container as well.
        restart: Boolean(container.livenessProbe),
    };
}
const DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const USUAL = {
    "@hourly": "0 * * * *",
    "@daily": "0 0 * * *",
    "@midnight": "0 0 * * *",
    "@weekly": "0 0 * * 0",
};
/** The times of a line for cron, if Qubefabric can express them. */
export function cron(text) {
    const [minute = "", hour = "", date, month, day = "", ...rest] = (USUAL[text] ?? text).trim().split(/\s+/);
    if (date !== "*" || month !== "*" || rest.length)
        return undefined;
    const days = [];
    for (const part of day === "*" ? [] : day.toLowerCase().split(",")) {
        const [first = "", last = first] = part.split("-");
        const place = (one) => (/^[0-7]$/.test(one) ? Number(one) : DAYS.indexOf(one));
        if (place(first) < 0 || place(last) < place(first))
            return undefined;
        days.push(...DAYS.slice(place(first), place(last) + 1));
    }
    const when = days.length ? { days: [...new Set(days)] } : {};
    const step = minute === "*" ? 1 : Number(minute.match(/^\*\/(\d+)$/)?.[1]);
    // Only then the steps fall on the same minutes of each hour.
    if (step && hour === "*")
        return 60 % step === 0 ? { everyMinutes: step, ...when } : undefined;
    const hours = Number(hour.match(/^\*\/(\d+)$/)?.[1]);
    if (minute === "0" && (hours || hour === "*")) {
        return 24 % (hours || 1) === 0 ? { everyMinutes: (hours || 1) * 60, ...when } : undefined;
    }
    const numbers = (one) => (/^\d+(,\d+)*$/.test(one) ? one.split(",") : undefined);
    const [minutes, all] = [numbers(minute), numbers(hour)];
    if (!minutes || !all)
        return undefined;
    const two = (one) => one.padStart(2, "0");
    return { at: all.flatMap((one) => minutes.map((other) => `${two(one)}:${two(other)}`)), ...when };
}
function program(container, pod, name, kept, all) {
    const line = empty(name, word(container.image));
    variables(container, line, all);
    volumes(container, pod, kept, line, all);
    const [entrypoint, ...rest] = list(container.command).map(word);
    if (entrypoint)
        line.entrypoint = entrypoint;
    line.words = [...rest, ...list(container.args).map(word)];
    const user = word(map(container.securityContext).runAsUser) || word(map(pod.securityContext).runAsUser);
    if (user)
        line.user = user;
    const limits = map(map(container.resources).limits);
    const memory = mebibytes(word(limits.memory));
    if (memory)
        line.memoryMib = memory;
    const cpu = word(limits.cpu);
    const percent = cpu.endsWith("m") ? Number.parseInt(cpu, 10) / 10 : Number(cpu) * 100;
    if (percent > 0)
        line.cpuPercent = Math.max(1, Math.round(percent));
    const health = check(container);
    if (health)
        line.health = health;
    return line;
}
/** All programs of Kubernetes files. */
export function fromKubernetes(documents) {
    const all = documents.map(map).flatMap((one) => (word(one.kind) === "List" ? list(one.items).map(map) : [one]));
    const lines = [];
    for (const one of all.filter((other) => WORKLOADS.includes(word(other.kind)))) {
        const kind = word(one.kind);
        const name = word(map(one.metadata).name);
        const spec = map(one.spec);
        const inner = kind === "CronJob" ? map(map(spec.jobTemplate).spec) : spec;
        const pod = kind === "Pod" ? spec : map(map(inner.template).spec);
        const kept = list(spec.volumeClaimTemplates).map((claim) => word(map(map(claim).metadata).name));
        const containers = list(pod.containers).map(map);
        for (const container of containers) {
            const own = containers.length > 1 ? `${name}-${word(container.name)}` : name;
            const line = program(container, pod, own, kept, all);
            if (/Job$/.test(kind))
                line.restart = false;
            if (kind === "CronJob") {
                const times = word(spec.schedule);
                const schedule = cron(times);
                if (schedule)
                    line.schedule = schedule;
                else
                    line.notes.push(`Its times (${times}) cannot be taken over. Please choose them under When it runs.`);
            }
            const stop = Number(word(pod.terminationGracePeriodSeconds));
            if (stop > 0)
                line.stopTimeoutSeconds = stop;
            if (Number(word(spec.replicas)) > 1)
                line.notes.push("It runs once here, not several times.");
            if (containers.length > 1) {
                line.notes.push("In Kubernetes, its programs share one network. Here each is a Cube, and they need a connection.");
            }
            if (list(pod.initContainers).length) {
                line.notes.push("In Kubernetes, other programs run before it. They are missing here.");
            }
            lines.push(line);
        }
    }
    return lines;
}
