// Prints the manifest of the template for S3 storage, so that the tests of real Cubes
// start exactly this one.
//
// Usage: node s3.mjs <partition> <size in MiB>

import { S3 } from "../../clients/web/dist/s3.js";

const [partition, size] = process.argv.slice(2);
const manifest = S3.manifest({ server: { kms: {}, partitions: { names: [] } } });
const volumes = manifest.volumes.map((one) => ({ ...one, partition, sizeMib: Number(size) }));
console.log(JSON.stringify({ ...manifest, volumes }, null, 2));
