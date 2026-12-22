import mountGroupData from "@jx3box/jx3box-data/data/xf/mount_group.json";
import xfData from "@jx3box/jx3box-data/data/xf/xf.json";

const treatKungfuIds = new Set<number>((mountGroupData.mount_group?.["治疗"] || []).map(Number));

const treatSchoolIds = new Set<number>(
    Object.values(xfData)
        .filter((xf) => treatKungfuIds.has(Number(xf.id)))
        .map((xf) => Number(xf.school))
);

export const canSchoolTreat = (schoolId?: SchoolIds | null) => {
    if (schoolId === null || schoolId === undefined) return false;
    return treatSchoolIds.has(Number(schoolId));
};

export const getDefaultCanTreat = (schoolId?: SchoolIds | null) => {
    return canSchoolTreat(schoolId);
};

export const normalizeCanTreat = (role: Pick<Role, "schoolId" | "canTreat">) => {
    if (!canSchoolTreat(role.schoolId)) return false;
    return role.canTreat ?? true;
};

/** 把快照时间（毫秒）格式化为本地时间，空值显示为空字符串 */
export const formatSnapshotTime = (value?: number): string => {
    if (!value) return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "";
    const pad = (number: number) => String(number).padStart(2, "0");
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(
        date.getMinutes()
    )}:${pad(date.getSeconds())}`;
};
