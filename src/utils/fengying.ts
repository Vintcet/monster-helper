/**
 * 枫影插件集「百战统计」的数据读取。
 *
 * 数据文件：<游戏目录>\JX3\bin\zhcn_hd\interface\LM#data\!all-users@zhcn_hd\userdata\monster_skills.db
 * SQLite 表 data(key NVARCHAR(256), value BLOB)：key 是角色 GUID，value 是自定义的 Lua 表二进制序列化。
 * 每条 value 含 name / spirit / endurance / levels / server / region / force / sex / time。
 *
 * 这里只实现一个足够读这张单表的 SQLite 读取器，避免把 sql.js 的 wasm 也带进打包产物。
 */

const utf8Decoder = new TextDecoder("utf-8", { fatal: true });
const gbkDecoder = new TextDecoder("gb18030");

function decodeText(bytes: Uint8Array): string {
    try {
        return utf8Decoder.decode(bytes);
    } catch {
        return gbkDecoder.decode(bytes);
    }
}

function u16be(data: Uint8Array, offset: number): number {
    return (data[offset] << 8) | data[offset + 1];
}

function u32be(data: Uint8Array, offset: number): number {
    return ((data[offset] << 24) | (data[offset + 1] << 16) | (data[offset + 2] << 8) | data[offset + 3]) >>> 0;
}

function u16le(data: Uint8Array, offset: number): number {
    return data[offset] | (data[offset + 1] << 8);
}

/** SQLite 的 varint：前 8 个字节每字节 7 位，第 9 个字节是完整 8 位。 */
function readVarint(data: Uint8Array, offset: number): [number, number] {
    let value = 0;
    for (let index = 0; index < 8; index += 1) {
        const byte = data[offset + index];
        value = value * 128 + (byte & 0x7f);
        if (byte < 0x80) return [value, offset + index + 1];
    }
    return [value * 256 + data[offset + 8], offset + 9];
}

/** 读取一条 SQLite 记录（payload），返回各列的值。 */
function parseSqliteRecord(payload: Uint8Array): unknown[] {
    let offset = 0;
    let headerLength = 0;
    [headerLength, offset] = readVarint(payload, offset);
    const serialTypes: number[] = [];
    while (offset < headerLength) {
        let serialType = 0;
        [serialType, offset] = readVarint(payload, offset);
        serialTypes.push(serialType);
    }
    const view = new DataView(payload.buffer, payload.byteOffset, payload.byteLength);
    let body = headerLength;
    const values: unknown[] = [];
    for (const serialType of serialTypes) {
        if (serialType === 0) {
            values.push(null);
        } else if (serialType === 1) {
            values.push(view.getInt8(body));
            body += 1;
        } else if (serialType === 2) {
            values.push(view.getInt16(body, false));
            body += 2;
        } else if (serialType === 3) {
            const value = (payload[body] << 16) | (payload[body + 1] << 8) | payload[body + 2];
            values.push(value & 0x800000 ? value - 0x1000000 : value);
            body += 3;
        } else if (serialType === 4) {
            values.push(view.getInt32(body, false));
            body += 4;
        } else if (serialType === 5) {
            const value = Number(view.getBigInt64(body, false) & 0xffffffffffffn);
            values.push(value);
            body += 6;
        } else if (serialType === 6) {
            values.push(Number(view.getBigInt64(body, false)));
            body += 8;
        } else if (serialType === 7) {
            values.push(view.getFloat64(body, false));
            body += 8;
        } else if (serialType === 8) {
            values.push(0);
        } else if (serialType === 9) {
            values.push(1);
        } else if (serialType >= 12 && serialType % 2 === 0) {
            const length = (serialType - 12) / 2;
            values.push(payload.slice(body, body + length));
            body += length;
        } else if (serialType >= 13 && serialType % 2 === 1) {
            const length = (serialType - 13) / 2;
            values.push(decodeText(payload.slice(body, body + length)));
            body += length;
        }
    }
    return values;
}

/** 从 SQLite 页里取 cell 的 payload，处理溢出的页。 */
function readSqlitePayload(data: Uint8Array, offset: number, payloadLength: number, pageSize: number, usableSize: number) {
    let localLength = payloadLength;
    if (payloadLength > usableSize) {
        const minLocal = Math.floor(((usableSize - 12) * 32) / 255) - 23;
        const maxLocal = minLocal + ((payloadLength - minLocal) % (usableSize - 4));
        localLength = payloadLength <= maxLocal ? payloadLength : minLocal;
    }
    const payload = new Uint8Array(payloadLength);
    payload.set(data.slice(offset, offset + localLength), 0);
    let written = localLength;
    let nextPage = payloadLength > localLength ? u32be(data, offset + localLength) : 0;
    while (written < payloadLength && nextPage > 0) {
        const pageStart = (nextPage - 1) * pageSize;
        const take = Math.min(usableSize - 4, payloadLength - written);
        payload.set(data.slice(pageStart + 4, pageStart + 4 + take), written);
        written += take;
        nextPage = u32be(data, pageStart);
    }
    return payload;
}

interface LuaValueReader {
    value: unknown;
    next: number;
}

/** 枫影/茗伊的 Lua 表序列化：t=table, s=string, n=number(f64le), b=bool。 */
function readLuaValue(data: Uint8Array, offset: number): LuaValueReader {
    const tag = String.fromCharCode(data[offset]);
    let index = offset + 1;
    if (tag === "s") {
        const length = u16le(data, index);
        index += 2;
        return { value: decodeText(data.slice(index, index + length)), next: index + length };
    }
    if (tag === "n") {
        const view = new DataView(data.buffer, data.byteOffset + index, 8);
        return { value: view.getFloat64(0, true), next: index + 8 };
    }
    if (tag === "b") {
        return { value: data[index] === 1, next: index + 1 };
    }
    if (tag === "t") {
        const count = u16le(data, index);
        index += 2;
        const table: Record<string, unknown> = {};
        for (let i = 0; i < count; i += 1) {
            const key = readLuaValue(data, index);
            index = key.next;
            const value = readLuaValue(data, index);
            index = value.next;
            table[String(key.value)] = value.value;
        }
        return { value: table, next: index };
    }
    throw new Error(`unknown lua value tag: ${tag}`);
}

function normalizeSnapshot(raw: Record<string, unknown>): FengyingSnapshot {
    const levels: Record<number, number> = {};
    const sourceLevels = (raw.levels || {}) as Record<string, unknown>;
    for (const [skillId, level] of Object.entries(sourceLevels)) {
        levels[Number(skillId)] = Number(level);
    }
    return {
        guid: String(raw.guid || ""),
        name: String(raw.name || ""),
        region: String(raw.region || ""),
        server: String(raw.server || ""),
        force: Number(raw.force || 0),
        sex: Number(raw.sex || 0),
        spirit: Number(raw.spirit || 0),
        endurance: Number(raw.endurance || 0),
        time: Number(raw.time || 0),
        levels,
    };
}

/**
 * 解析 monster_skills.db 的全部角色快照。
 * 表 data 的每一行：key=角色 GUID (text)，value=序列化 Lua 表 (blob)。
 */
export function parseFengyingMonsterSkillsDb(data: Uint8Array): FengyingSnapshot[] {
    const magic = new TextDecoder().decode(data.slice(0, 16));
    if (magic !== "SQLite format 3\0") throw new Error("不是有效的 SQLite 数据库");
    let pageSize = u16be(data, 16);
    if (pageSize === 1) pageSize = 65536;
    const usableSize = pageSize - data[20];
    const pageCount = Math.floor(data.length / pageSize);
    const snapshots: FengyingSnapshot[] = [];
    for (let pageNumber = 1; pageNumber <= pageCount; pageNumber += 1) {
        const pageStart = (pageNumber - 1) * pageSize;
        const headerOffset = pageNumber === 1 ? 100 : 0;
        if (data[pageStart + headerOffset] !== 0x0d) continue; // 只看 table b-tree 的叶子页
        const cellCount = u16be(data, pageStart + headerOffset + 3);
        const pointersStart = pageStart + headerOffset + 8;
        for (let cell = 0; cell < cellCount; cell += 1) {
            let offset = pageStart + u16be(data, pointersStart + cell * 2);
            let payloadLength = 0;
            [payloadLength, offset] = readVarint(data, offset);
            offset = readVarint(data, offset)[1];
            const payload = readSqlitePayload(data, offset, payloadLength, pageSize, usableSize);
            try {
                const values = parseSqliteRecord(payload);
                if (values.length < 2 || typeof values[0] !== "string" || !(values[1] instanceof Uint8Array)) continue;
                const parsed = readLuaValue(values[1], 0).value as Record<string, unknown>;
                // 个别设置型记录会包成 { v, d }，兼容一下
                const record = parsed && typeof parsed === "object" && "d" in parsed ? (parsed.d as Record<string, unknown>) : parsed;
                if (!record || typeof record !== "object" || !("levels" in record) || !("spirit" in record)) continue;
                const snapshot = normalizeSnapshot(record);
                if (snapshot.guid || snapshot.name) snapshots.push(snapshot);
            } catch {
                // sqlite_master 等其它表记录解析失败时直接跳过
            }
        }
    }
    snapshots.sort((a, b) => a.time - b.time);
    return snapshots;
}

/** 秒级的快照时间转成毫秒时间戳 */
export function fengyingTimeToMs(time: number): number {
    return time > 0 ? time * 1000 : 0;
}
