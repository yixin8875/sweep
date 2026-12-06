import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const searchRoot = path.resolve(process.argv[2] ?? path.join(repoRoot, 'src-tauri/target'))

const configPath = path.join(repoRoot, 'src-tauri/tauri.conf.json')
const config = JSON.parse(fs.readFileSync(configPath, 'utf8'))
const pubkeyBase64 = config?.plugins?.updater?.pubkey
if (typeof pubkeyBase64 !== 'string' || pubkeyBase64.length === 0) {
  console.error('No plugins.updater.pubkey configured in tauri.conf.json')
  process.exit(1)
}

const pubLines = Buffer.from(pubkeyBase64, 'base64').toString('utf8').trim().split(/\r?\n/)
const pubRaw = Buffer.from(pubLines[1] ?? '', 'base64')
if (pubRaw.length !== 42 || pubRaw.subarray(0, 2).toString() !== 'Ed') {
  console.error('plugins.updater.pubkey is not a valid minisign public key')
  process.exit(1)
}
const pubKeyId = pubRaw.subarray(2, 10).toString('hex')
const verifier = crypto.createPublicKey({
  key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), pubRaw.subarray(10)]),
  format: 'der',
  type: 'spki'
})

function collectSignatures(dir) {
  const found = []
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      found.push(...collectSignatures(full))
    } else if (entry.name.endsWith('.sig')) {
      found.push(full)
    }
  }
  return found
}

function parseSignature(sigPath) {
  const raw = fs.readFileSync(sigPath, 'utf8').trim()
  let text = raw
  if (!raw.includes('untrusted comment:')) {
    const decoded = Buffer.from(raw, 'base64').toString('utf8')
    if (decoded.includes('untrusted comment:')) text = decoded
  }
  const lines = text.split(/\r?\n/)
  const sigRaw = Buffer.from(lines[1] ?? '', 'base64')
  if (sigRaw.length < 74) {
    throw new Error('signature payload is too short')
  }
  return sigRaw
}

function verify(artifactPath, sigPath) {
  const data = fs.readFileSync(artifactPath)
  const sigRaw = parseSignature(sigPath)
  const keyId = sigRaw.subarray(2, 10).toString('hex')
  if (keyId !== pubKeyId) {
    throw new Error(`signature key id ${keyId} does not match configured key ${pubKeyId}`)
  }
  const algorithm = sigRaw.subarray(0, 2).toString()
  const payload =
    algorithm === 'ED'
      ? crypto.createHash('blake2b512').update(data).digest()
      : data
  if (!crypto.verify(null, payload, verifier, sigRaw.subarray(10))) {
    throw new Error('signature verification failed')
  }
}

if (!fs.existsSync(searchRoot)) {
  console.error(`Build output not found: ${searchRoot}`)
  process.exit(1)
}

const signatures = collectSignatures(searchRoot)
let failures = 0
let verified = 0
for (const sigPath of signatures) {
  const artifactPath = sigPath.slice(0, -4)
  const name = path.basename(artifactPath)
  if (!fs.existsSync(artifactPath)) {
    // A restored build cache can leave a signature from an older run without
    // its artifact. That is stale output, not a bad signature, so skip it and
    // still require at least one real signature to verify.
    console.warn(`SKIP ${name}: signature has no matching artifact`)
    continue
  }
  try {
    verify(artifactPath, sigPath)
    console.log(`OK   ${name}`)
    verified += 1
  } catch (error) {
    console.error(`FAIL ${name}: ${error instanceof Error ? error.message : error}`)
    failures += 1
  }
}

if (verified === 0) {
  console.error(`No updater signature could be verified under ${searchRoot}`)
  process.exit(1)
}
if (failures > 0) {
  console.error(`${failures} of ${signatures.length} signatures failed`)
  process.exit(1)
}
console.log(`Verified ${verified} updater signature(s) with the configured public key`)
