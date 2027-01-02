// The template for S3 storage.
import { intended } from "./space.js";
const ACCESS = "s3-access-key";
const SECRET = "s3-secret-key";
/** So much of a partition stays free next to the volume. */
const KEPT = 256;
export const S3 = {
    key: "s3",
    title: "S3 storage",
    about: "Stores files for programs that speak S3, such as backups and pictures. The program is RustFS.",
    image: "docker.io/rustfs/rustfs:1.1.0",
    name: "s3",
    manifest: (overview) => {
        const place = intended(overview);
        const room = place ? Math.max(place.sizeMib - Math.ceil(place.sizeMib / 50) - KEPT, 256) : 10240;
        const data = { path: "/data", sizeMib: overview.server.kms ? room : 256 };
        const kept = { name: "data", ...data, ...(place ? { partition: place.partition } : {}) };
        return {
            version: 1,
            label: "L1",
            cpuPercent: 200,
            stopTimeoutSeconds: 30,
            restart: true,
            memoryMib: 1024,
            processes: 256,
            user: "rustfs",
            environment: {
                RUSTFS_VOLUMES: "/data",
                RUSTFS_ADDRESS: ":9000",
                RUSTFS_CONSOLE_ADDRESS: ":9001",
                RUSTFS_ACCESS_KEY_FILE: `/run/secrets/${ACCESS}`,
                RUSTFS_SECRET_KEY_FILE: `/run/secrets/${SECRET}`,
                // Without a folder, its messages are the output of the Cube.
                RUSTFS_OBS_LOG_DIRECTORY: "",
            },
            secrets: [{ name: ACCESS }, { name: SECRET }],
            writable: [{ path: "/tmp", sizeMib: 64 }, ...(overview.server.kms ? [] : [data])],
            volumes: overview.server.kms ? [kept] : [],
            health: { port: 9000, path: "/health/ready", startSeconds: 60 },
        };
    },
    notes: ({ server }) => [
        ...([ACCESS, SECRET].every((wanted) => server.secrets.some(({ name }) => name === wanted))
            ? []
            : [
                `Store two secrets first, below under Variables and files: ${ACCESS} is the name for signing in, ` +
                    `${SECRET} the password. Programs that use the storage need both.`,
            ]),
        server.kms
            ? "Its data is kept in an encrypted volume. Choose its partition and size under Data."
            : "This server is not connected to a KMS, so there are no volumes yet. ITS DATA IS LOST " +
                "AT EVERY STOP. Good for a try, not for anything else.",
        "Programs reach it on port 9000. Allow Cubes on the page Connections, or publish a website for it on the page Ingress. " +
            "Its own web interface listens on port 9001.",
    ],
};
