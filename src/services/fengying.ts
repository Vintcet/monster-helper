import { invoke, isTauri } from "@tauri-apps/api/core";
import { parseFengyingMonsterSkillsDb } from "@/utils/fengying";

interface FengyingDbFile {
    path: string;
    bytes: number[];
}

export interface FengyingReadResult {
    path: string;
    snapshots: FengyingSnapshot[];
}

/** 自动检测电脑上的剑网3安装目录（会扫盘符并在 PowerShell 可读时问当前游戏进程）。 */
export const detectGameDirs = async (): Promise<string[]> => {
    if (!isTauri()) return [];
    try {
        return await invoke<string[]>("detect_game_dirs");
    } catch {
        return [];
    }
};

/** 按选定的游戏安装位置，找到 LM#data 下的 monster_skills.db 并解析全部角色快照。 */
export const readFengyingDb = async (gameDir: string): Promise<FengyingReadResult> => {
    if (!isTauri()) throw new Error("浏览器预览无法读取本地目录，请使用桌面端或手动选择 monster_skills.db 文件");
    const file = await invoke<FengyingDbFile>("read_fengying_db", { gameDir });
    return {
        path: file.path,
        snapshots: parseFengyingMonsterSkillsDb(new Uint8Array(file.bytes)),
    };
};

/** 浏览器环境兜底：用户直接选 monster_skills.db 文件 */
export const parseFengyingFile = async (file: File): Promise<FengyingSnapshot[]> => {
    return parseFengyingMonsterSkillsDb(new Uint8Array(await file.arrayBuffer()));
};
