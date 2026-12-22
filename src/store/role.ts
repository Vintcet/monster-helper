import {
    bossList,
    levelSpiritEnduranceCoef,
    MAX_SKILL_LEVEL,
    noSpiritEnduranceSkills,
    noThreeLevelSpiritEnduranceSkills,
    sameLevelCollectBonus,
    sameLevelCollectThresholds,
    teachSpritEnduranceRequire,
} from "@/assets/data/game";
import { useGameStore } from "./game";
import { chain, countBy } from "lodash";
import { useSettingStore } from "./setting";
import { setCustomRoleValue } from "@/utils/stat-custom";
import { defaultRole } from "@/assets/data/role";
import { getDefaultCanTreat } from "@/utils/role";

interface SpiritAndEnduranceCalcResult {
    spirit: number;
    endurance: number;
    teach: string[][];
    threeSkillSpiritEndurance: number;
    bossSpiritEndurance: Record<
        string,
        {
            spirit: number;
            endurance: number;
            collectLevel: number;
            collectCount: number;
            collectTotal: number;
        }
    >;
}
const spiritAndEnduranceCache = new Map<string, ComputedRef<SpiritAndEnduranceCalcResult>>();

const skillLevelMapCache = new Map<string, ComputedRef<Record<number, number>>>();
const roleBookMapCache = new Map<string, ComputedRef<Record<number, Record<number, number>>>>();

// 用户角色数据
export const useRoleStore = defineStore("role", {
    state: () => ({
        roles: [] as Role[],
        accountOrder: [] as string[],
    }),
    actions: {
        resetCd() {
            const customColumns = useSettingStore().stat.columns.filter((item) => item.type === "custom" && item.refresh) as CustomStatSetting[];
            this.roles.forEach((role) => {
                role.cd = false; // 重置百战CD
                role.cdRemark = ""; // 重置百战CD备注
                role.teachCount = 20; // 重置传功计数
                role.taughtCount = 0; // 重置被传功计数
                customColumns.forEach((column) => {
                    setCustomRoleValue(role, column, column.default);
                });

            });
        },
        deleteRole(id: string) {
            const index = this.roles.findIndex((r) => r.id === id);
            if (index === -1) return;
            this.roles.splice(index, 1);
        },
        updateRole(id: string, payload: Partial<Role>) {
            const role = this.roles.find((r) => r.id === id);
            if (!role) return;
            Object.assign(role, payload);
        },
        getRoleById(id: string) {
            return this.roles.find((r) => r.id === id);
        },
        _getSkillLevelMap(role: Role): ComputedRef<Record<number, number>> {
            return computed(() => chain(role.skills).keyBy("id").mapValues("level").value());
        },
        getSkillLevelMap(role: Role): ComputedRef<Record<number, number>> {
            if (skillLevelMapCache.has(role.id!)) {
                return skillLevelMapCache.get(role.id!)!;
            }
            const result = this._getSkillLevelMap(role);
            skillLevelMapCache.set(role.id!, result);
            return result;
        },
        _getBookMap(role: Role): ComputedRef<Record<number, Record<number, number>>> {
            return computed(() => {
                const books = countBy(role.inventory.map((item) => `${item.id}-${item.level}`));
                const bookMap: Record<number, Record<number, number>> = {};
                for (const [key, count] of Object.entries(books)) {
                    const [id, level] = key.split("-").map(Number);
                    if (!bookMap[id]) bookMap[id] = {};
                    bookMap[id][level] = (bookMap[id][level] || 0) + count;
                }
                return bookMap;
            });
        },
        getBookMap(role: Role): ComputedRef<Record<number, Record<number, number>>> {
            if (roleBookMapCache.has(role.id!)) {
                return roleBookMapCache.get(role.id!)!;
            }
            const result = this._getBookMap(role);
            roleBookMapCache.set(role.id!, result);
            return result;
        },
        _calcSpiritAndEndurance(role: Role): SpiritAndEnduranceCalcResult {
            let result: SpiritAndEnduranceCalcResult = {
                spirit: 10000,
                endurance: 10000,
                teach: Array.from({ length: MAX_SKILL_LEVEL + 1 }, () => []) as string[][],
                threeSkillSpiritEndurance: 0,
                bossSpiritEndurance: {} as Record<
                    string,
                    {
                        spirit: number;
                        endurance: number;
                        collectLevel: number;
                        collectCount: number;
                        collectTotal: number;
                    }
                >,
            }; // 精耐初始值
            if (!role.skills?.length) return result;
            // 1. 新版“重数收集”成就：首次收集 3/10/20 本相同重数的招式
            // （分档数值官方未公布，sameLevelCollectBonus 里先用三个枫影快照反推的暂定值）
            const skillLevelCount = Array.from({ length: MAX_SKILL_LEVEL + 1 }, () => 0);
            for (const skill of role.skills) {
                if (noThreeLevelSpiritEnduranceSkills.has(skill.id)) continue;
                if (skill.level > skillLevelCount.length - 1) continue; // 超出范围的技能等级
                skillLevelCount[skill.level] += 1;
            }
            // 「相同重数」按同一等级的技能本数算：取各等级里最多的一档
            const maxSameLevelCount = Math.max(...skillLevelCount);
            for (const [index, threshold] of sameLevelCollectThresholds.entries()) {
                if (maxSameLevelCount >= threshold) {
                    result.spirit += sameLevelCollectBonus[index];
                    result.endurance += sameLevelCollectBonus[index];
                }
            }
            result.threeSkillSpiritEndurance = result.spirit;
            // 2. boss 全收集精耐
            const skillIdMap = this.getSkillLevelMap(role).value;
            for (const { name, coef } of bossList.value) {
                if (!coef) continue; // 没有精耐系数，跳过
                let bossSpirit = 0;
                let bossEndurance = 0;
                let highestTeachLevel = 0; // 可传功等级
                let collectLevel = 0; // 全收集等级
                // 取出属于该boss的计算精耐的技能
                const bossSkills = useGameStore().skills.filter(
                    (s) =>
                        s.belongBoss?.includes(name) &&
                        !noSpiritEnduranceSkills.has(s.id) &&
                        !noThreeLevelSpiritEnduranceSkills.has(s.id) &&
                        (s.gender === null || s.gender == role.gender)
                );
                if (bossSkills.length === 0) continue; // 没有技能，跳过
                const actualCoef = typeof coef[0] === "number" ? coef : role.gender === "female" ? coef[0] : coef[1];
                let enoughLevelSkill = [];
                for (const [level, levelCoef] of levelSpiritEnduranceCoef.entries()) {
                    // 如果所有技能都大于等于该等级，则增加精耐
                    enoughLevelSkill = bossSkills.filter((s) => (skillIdMap[s.id] || 0) >= level);
                    if (enoughLevelSkill.length === bossSkills.length) {
                        bossSpirit += levelCoef * actualCoef[0];
                        bossEndurance += levelCoef * actualCoef[1];
                        collectLevel = level; // 更新全收集等级
                        if (level > 3) {
                            // 3级以上可以传功，可传功等级为 全收集等级 - 2
                            highestTeachLevel = level - 2;
                        }
                    } else {
                        break;
                    }
                }
                result.bossSpiritEndurance[name] = {
                    spirit: bossSpirit,
                    endurance: bossEndurance,
                    collectCount: enoughLevelSkill.length, // 初始收集数为0
                    collectTotal: bossSkills.length, // 总收集数
                    collectLevel: collectLevel + 1, // 全收集等级
                };
                result.spirit += bossSpirit;
                result.endurance += bossEndurance;

                result.teach[highestTeachLevel].push(name);
            }
            // 3. 传功技能计算
            // 计算当前精耐可以传功的最大数值
            const effectiveValue = Math.max(result.spirit, result.endurance);
            for (const [level, requireValue] of teachSpritEnduranceRequire.entries()) {
                if (!requireValue) continue;
                if (effectiveValue < requireValue) {
                    // 如果精耐最大值小于当前等级的传功需求，该等级的boss移到上一级
                    if (level > 0) {
                        result.teach[level - 1].push(...result.teach[level]);
                        result.teach[level] = [];
                    }
                }
            }

            return result;
        },
        /**
         * 把从枫影插件 LM#data 读到的快照写入角色列表。
         * 按枫影的 guid 找已有角色（没有 guid 时按 名字+服务器），重复导入只更新快照字段，
         * 不动进度、备注、仓库这些本地数据。
         */
        importFengyingSnapshots(snapshots: FengyingSnapshot[]) {
            const result = { created: 0, updated: 0 };
            for (const snapshot of snapshots) {
                const id = `fengying-${snapshot.guid}`;
                let role = this.roles.find(
                    (r) =>
                        r.fengyingGuid === snapshot.guid ||
                        r.id === id ||
                        (r.name === snapshot.name && r.server === snapshot.server)
                );
                if (!role) {
                    role = {
                        ...defaultRole,
                        id,
                        account: snapshot.region,
                        server: snapshot.server,
                        name: snapshot.name,
                        skills: [],
                        inventory: [],
                    };
                    this.roles.push(role);
                    result.created += 1;
                } else {
                    result.updated += 1;
                }
                role.fengyingGuid = snapshot.guid;
                role.name = snapshot.name;
                role.server = snapshot.server;
                if (!role.account) role.account = snapshot.region;
                role.schoolId = snapshot.force ? (String(snapshot.force) as SchoolIds) : null;
                role.gender = snapshot.sex === 2 ? "female" : "male";
                role.skills = Object.entries(snapshot.levels)
                    .map(([skillId, level]) => ({ id: Number(skillId), level: Number(level) }))
                    .filter((skill) => skill.level > 0)
                    .sort((a, b) => a.id - b.id);
                if (role.canTreat === undefined) role.canTreat = getDefaultCanTreat(role.schoolId);
                role.snapshotTime = snapshot.time * 1000;
                role.snapshotSource = "fengying";
            }
            return result;
        },
        calcSpiritAndEndurance(role: Role) {
            if (spiritAndEnduranceCache.has(role.id!)) {
                return spiritAndEnduranceCache.get(role.id!)!;
            }
            const result = computed(() => this._calcSpiritAndEndurance(role));
            spiritAndEnduranceCache.set(role.id!, result);
            return result;
        },
    },
});
