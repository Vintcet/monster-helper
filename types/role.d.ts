type SchoolIds = keyof typeof import("@jx3box/jx3box-data/data/xf/schoolid.json");
type Gender = "male" | "female";
interface Role {
    id?: string;
    account: string;
    server: string;
    name: string;
    schoolId: SchoolIds | null;
    gender: Gender;
    canTreat?: boolean;
    skills: RoleSkill[];
    inventory: SkillBook[];
    // 角色备注
    remark?: string;
    // 本周进度
    cd?: boolean;
    cdRemark?: string;
    // 传功计数
    teachCount?: number;
    taughtCount?: number;
    // 账号内用的排序
    order?: number;
    // 表格排序
    tableOrder?: number;
    // 自定义列
    customValue?: Record<string, CustomStatValue>;
    // 枫影插件「百战统计」的快照信息
    fengyingGuid?: string;
    /** 快照时间（毫秒时间戳） */
    snapshotTime?: number;
    snapshotSource?: "fengying";
}

interface RoleSkill {
    id: number;
    level: number;
}

/** 从枫影插件 LM#data/!all-users@zhcn_hd/userdata/monster_skills.db 解出的一条角色快照 */
interface FengyingSnapshot {
    guid: string;
    name: string;
    region: string;
    server: string;
    force: number;
    sex: number;
    spirit: number;
    endurance: number;
    /** Unix 秒；写进角色时 ×1000 转毫秒 */
    time: number;
    levels: Record<number, number>;
}

interface InventoryItem {
    itemId: number;
}

interface SkillBook extends RoleSkill { }
