<template>
    <n-flex vertical :size="10" class="m-fengying">
        <n-h6 prefix="bar">枫影百战数据</n-h6>
        <n-alert type="info" title="从枫影插件集「百战统计」读取">
            选择游戏安装位置后，程序会去
            <n-text code>interface\LM#data\!all-users@zhcn_hd\userdata\monster_skills.db</n-text>
            读所有角色的精神、耐力、百战技能重数和快照时间。
        </n-alert>
        <n-flex :wrap="false" :align="'center'" :size="8">
            <n-input
                v-model:value="gameDir"
                placeholder="游戏安装位置，例如 K:\SeasunGame 或 K:\SeasunGame\Game\JX3"
                clearable
            />
            <n-button :loading="detecting" @click="onDetect">自动检测</n-button>
            <n-button type="primary" :loading="loading" @click="onRead">读取枫影数据</n-button>
        </n-flex>
        <n-flex v-if="detectedDirs.length > 1" vertical :size="2">
            <n-text depth="3">检测到多个游戏目录，点击切换：</n-text>
            <n-button v-for="dir in detectedDirs" :key="dir" text type="primary" size="tiny" @click="onPickDir(dir)">
                {{ dir }}
            </n-button>
        </n-flex>
        <n-text v-if="dbPath" depth="3">数据文件：{{ dbPath }}</n-text>
        <n-text v-if="error" type="error">{{ error }}</n-text>

        <template v-if="snapshots.length">
            <n-flex align="center" justify="space-between">
                <n-text strong>读到 {{ snapshots.length }} 个角色的快照（快照时间来自枫影，可看时效）</n-text>
                <n-button type="primary" @click="onImportAll">全部导入角色列表</n-button>
            </n-flex>
            <table class="m-fengying-table">
                <thead>
                    <tr>
                        <th>角色</th>
                        <th>大区</th>
                        <th>服务器</th>
                        <th>精神</th>
                        <th>耐力</th>
                        <th>技能数</th>
                        <th>快照时间</th>
                    </tr>
                </thead>
                <tbody>
                    <tr v-for="item in snapshots" :key="item.guid">
                        <td>{{ item.name }}</td>
                        <td>{{ item.region }}</td>
                        <td>{{ item.server }}</td>
                        <td>{{ item.spirit }}</td>
                        <td>{{ item.endurance }}</td>
                        <td>{{ Object.keys(item.levels).length }}</td>
                        <td>{{ formatSnapshotTime(item.time * 1000) }}</td>
                    </tr>
                </tbody>
            </table>
        </template>
        <n-text v-else-if="loaded" depth="3">数据库里没有读到角色快照。</n-text>
    </n-flex>
</template>

<script setup lang="ts">
import { useMessage } from "naive-ui";
import { useSettingStore } from "@/store/setting";
import { useRoleStore } from "@/store/role";
import { detectGameDirs, readFengyingDb } from "@/services/fengying";
import { formatSnapshotTime } from "@/utils/role";

const message = useMessage();
const settingStore = useSettingStore();
const roleStore = useRoleStore();

const gameDir = computed({
    get: () => settingStore.fengying.gameDir,
    set: (value: string) => {
        settingStore.fengying.gameDir = value;
    },
});
const detecting = ref(false);
const loading = ref(false);
const loaded = ref(false);
const error = ref("");
const dbPath = ref("");
const detectedDirs = ref<string[]>([]);
const snapshots = ref<FengyingSnapshot[]>([]);

const onRead = async () => {
    error.value = "";
    if (!gameDir.value.trim()) {
        error.value = "请先填写游戏安装位置，或点击“自动检测”。";
        return;
    }
    loading.value = true;
    try {
        const result = await readFengyingDb(gameDir.value.trim());
        snapshots.value = result.snapshots;
        dbPath.value = result.path;
        loaded.value = true;
        if (result.snapshots.length) message.success(`读到 ${result.snapshots.length} 条枫影角色快照`);
    } catch (reason) {
        snapshots.value = [];
        loaded.value = false;
        dbPath.value = "";
        error.value = String(reason);
    } finally {
        loading.value = false;
    }
};

const onPickDir = (dir: string) => {
    gameDir.value = dir;
    void onRead();
};

const onDetect = async () => {
    detecting.value = true;
    error.value = "";
    try {
        const dirs = await detectGameDirs();
        detectedDirs.value = dirs;
        if (!dirs.length) {
            error.value = "没有自动找到游戏目录。请手动填写游戏安装位置（例如 K:\\SeasunGame）。";
            return;
        }
        gameDir.value = dirs[0];
        message.success(`检测到游戏目录：${dirs[0]}`);
        await onRead();
    } finally {
        detecting.value = false;
    }
};

const onImportAll = () => {
    if (!snapshots.value.length) return;
    const result = roleStore.importFengyingSnapshots(snapshots.value);
    message.success(`导入完成：新增 ${result.created} 个角色，更新 ${result.updated} 个角色`);
};
</script>

<style lang="less" scoped>
.m-fengying-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 13px;

    th,
    td {
        border: 1px solid #e5e7eb;
        padding: 4px 8px;
        text-align: left;
    }

    th {
        background: rgba(128, 128, 128, 0.08);
    }
}
</style>
