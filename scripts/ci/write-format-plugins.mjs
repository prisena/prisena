import { checkWireContracts } from './plugin-wire-contracts.mjs';
import { spawnSync } from 'node:child_process';
import { updatePublicContract, repositoryRoot } from './plugin-sdk-contract.mjs';
checkWireContracts(repositoryRoot);
updatePublicContract('write');
const result = spawnSync('cargo', ['run', '--locked', '--quiet', '-p', 'prisena-format-plugin-host',
  '--bin', 'prisena-format-plugin-assets', '--', 'write'], { cwd: repositoryRoot, stdio: 'inherit' });
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
