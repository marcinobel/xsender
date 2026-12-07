// Runs gSender's own GCodeVirtualizer (from .refs/gsender) over example files
// and prints what gSender reports for each: total lines and bounding box.
// Used only as a test oracle; no gSender code is copied into xsender.
import GCodeVirtualizer from 'app/lib/GCodeVirtualizer';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

const dir = process.argv[2];
const out: Record<string, unknown> = {};
for (const name of readdirSync(dir).sort()) {
    if (!/\.(nc|gcode|ngc|tap|txt|cnc)$/i.test(name)) continue;
    const content = readFileSync(join(dir, name), 'utf8');
    const vm = new (GCodeVirtualizer as any)({
        addLine: () => {},
        addCurve: () => {},
        addArcCurve: () => {},
        callback: () => {},
    });
    for (const line of content.split(/\r?\n/)) vm.virtualize(line);
    const s = vm.generateFileStats();
    out[name] = { total: s.total, bbox: s.bbox, units: s.fileModal, toolchanges: s.toolchanges.length, invalid: s.invalidLines.length };
}
process.stdout.write(JSON.stringify(out, null, 1) + '\n');
