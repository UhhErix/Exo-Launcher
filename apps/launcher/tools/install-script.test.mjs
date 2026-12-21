import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { resolve, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const scriptPath = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'Install-ExoLauncher.ps1')

test('Install-ExoLauncher.ps1 targets single /v1/launcher/latest feed and keeps epoch and integrity checks', () => {
  const source = readFileSync(scriptPath, 'utf8')
  assert.match(source, /\$Manifest\s*=\s*'https:\/\/updates\.getexo\.app\/v1\/launcher\/latest'/)
  assert.doesNotMatch(source, /launcher-beta/)
  assert.match(source, /Test-ExoReleaseEpoch \$release\.epoch/)
  assert.ok(source.indexOf('Test-ExoReleaseEpoch $release.epoch') < source.indexOf('Invoke-WebRequest'), 'epoch must be checked before downloading')
  assert.match(source, /StartsWith\('https:\/\/updates\.getexo\.app\/'/)
  assert.match(source, /Get-FileHash -LiteralPath \$sfx -Algorithm SHA256/)
  assert.match(source, /\$downloaded\.Length -ne \[long\]\$check\.size/)
  assert.match(source, /Test-ExoInstallerProductName \$versionInfo\.ProductName/)
  assert.match(source, /\$versionInfo\.FileDescription -cne 'Exo Launcher Setup'/)
})

test('Install-ExoLauncher.ps1 Test-ExoReleaseEpoch refuses legacy manifests without epoch >= 2', () => {
  const cases = [
    [2, true],
    [3, true],
    [1, false],
    [0, false],
    [-1, false],
    ['2', false],
    [null, false],
  ]
  const ps = `
    $errors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($env:EXO_INSTALL_SCRIPT, [ref]$null, [ref]$errors)
    if ($errors.Count -gt 0) { throw "Parse errors: $($errors -join '; ')" }
    $fn = $ast.Find({ param($node) $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Test-ExoReleaseEpoch' }, $true)
    if (-not $fn) { throw 'Test-ExoReleaseEpoch not found' }
    Invoke-Expression $fn.Extent.Text
    $cases = ConvertFrom-Json $env:EXO_CASES_JSON
    $results = foreach ($c in $cases) {
      [PSCustomObject]@{ input = $c[0]; expected = [bool]$c[1]; actual = [bool](Test-ExoReleaseEpoch $c[0]) }
    }
    $results | ConvertTo-Json -Compress
  `
  const run = spawnSync('pwsh', ['-NoProfile', '-Command', ps], {
    encoding: 'utf8',
    env: { ...process.env, EXO_INSTALL_SCRIPT: scriptPath, EXO_CASES_JSON: JSON.stringify(cases) },
  })
  assert.equal(run.status, 0, `pwsh failed: ${run.stdout}${run.stderr}`)
  for (const row of JSON.parse(run.stdout.trim())) {
    assert.equal(row.actual, row.expected, `Epoch=${JSON.stringify(row.input)}`)
  }
})

test('Install-ExoLauncher.ps1 Test-ExoInstallerProductName accepts exact stable/beta names and rejects invalid names', () => {
  const cases = [
    ['Exo Launcher', true],
    ['Exo Launcher Beta 0.1.0', true],
    ['Exo Launcher Beta 0.0.1', true],
    ['Exo Launcher Beta 0.2.0', true],
    ['Exo Launcher Beta 0.10.3', true],
    ['Exo Launcher Beta 0.1.0-rc.1', true],
    ['Exo Launcher Beta 0.1.0-beta-1', true],
    ['Exo Launcher Beta ', false],
    ['Exo Launcher Beta', false],
    ['Exo Launcher Beta 0.0.0', false],
    ['Exo Launcher Beta 0.01.0', false],
    ['Exo Launcher Beta 0.1.00', false],
    ['Exo Launcher Beta 0.1.01', false],
    ['Exo Launcher Beta 0.1.0---', false],
    ['Exo Launcher Beta 0.1.0-', false],
    ['Exo Launcher Beta 0.1.0-.1', false],
    ['Exo Launcher Beta 0.1.0-rc.', false],
    ['Exo Launcher Beta 1.0.0', false],
    ['Exo Launcher Beta 4.1.0', false],
    ['Exo Launcher Beta anything', false],
    ['Exo Launcher Beta 0.1.0 extra', false],
    ['Exo Launcher Beta 0.1.0\n', false],
    ['exo launcher', false],
    ['Other App', false],
    ['', false],
    [null, false],
    [42, false],
  ]

  const ps = `
    $errors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($env:EXO_INSTALL_SCRIPT, [ref]$null, [ref]$errors)
    if ($errors.Count -gt 0) { throw "Parse errors: $($errors -join '; ')" }
    $fn = $ast.Find({ param($node) $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Test-ExoInstallerProductName' }, $true)
    if (-not $fn) { throw 'Test-ExoInstallerProductName not found' }
    Invoke-Expression $fn.Extent.Text
    $cases = ConvertFrom-Json $env:EXO_CASES_JSON
    $results = foreach ($c in $cases) {
      [PSCustomObject]@{ input = $c[0]; expected = [bool]$c[1]; actual = [bool](Test-ExoInstallerProductName $c[0]) }
    }
    $results | ConvertTo-Json -Compress
  `

  const run = spawnSync('pwsh', ['-NoProfile', '-Command', ps], {
    encoding: 'utf8',
    env: {
      ...process.env,
      EXO_INSTALL_SCRIPT: scriptPath,
      EXO_CASES_JSON: JSON.stringify(cases),
    },
  })
  assert.equal(run.status, 0, `pwsh failed: ${run.stdout}${run.stderr}`)
  const parsed = JSON.parse(run.stdout.trim())
  for (const row of parsed) {
    assert.equal(row.actual, row.expected, `ProductName=${JSON.stringify(row.input)}`)
  }
})
