import { printVerifyResult, runVerify } from './lib/verify'

const result = runVerify({ production: true })
printVerifyResult(result)
if (!result.ok) process.exit(1)
