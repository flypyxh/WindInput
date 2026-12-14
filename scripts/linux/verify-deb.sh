#!/usr/bin/env bash
# 发布前硬门禁：核对一个 .deb 是否「真是这个架构的、22.04 上装得起来的、东西齐的」。
#
#   scripts/linux/verify-deb.sh <deb> [期望架构：amd64|arm64，默认取 deb 自己的 Architecture]
#
# 查的都是「静默坏包」类问题（装得上、跑不起来，或在别的机器上才炸）：
#   1. control 的 Architecture 与期望一致（防 arm 包被标成 amd64 后 apt 在 amd64 上装它）；
#   2. 包内每个 ELF 的机器类型与架构一致（防构建脚本悄悄用了别的 target）；
#   3. 动态符号引用的 glibc 版本不超过 2.35（Depends 写的是 libc6 >= 2.35，超了就是谎报）；
#   4. 关键文件齐全、词库不是残缺的；
#   5. 没有 group/other 可写的文件；maintainer 脚本能过 sh -n。
set -euo pipefail

DEB="${1:?用法: verify-deb.sh <deb> [amd64|arm64]}"
[[ -f "$DEB" ]] || { echo "找不到 $DEB" >&2; exit 1; }
WANT="${2:-}"
MAX_GLIBC="2.35"

fail=0
bad() { echo "  ✗ $*" >&2; fail=1; }
ok()  { echo "  ✓ $*"; }

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
dpkg-deb -x "$DEB" "$T/root"
dpkg-deb -e "$DEB" "$T/ctl"

echo "== $DEB"
ARCH="$(dpkg-deb -f "$DEB" Architecture)"
[[ -n "$WANT" ]] || WANT="$ARCH"
if [[ "$ARCH" == "$WANT" ]]; then ok "Architecture = $ARCH"; else bad "Architecture 是 $ARCH，期望 $WANT"; fi
case "$WANT" in
    amd64) ELF_MACHINE="Advanced Micro Devices X86-64" ;;
    arm64) ELF_MACHINE="AArch64" ;;
    *) echo "不认识的架构: $WANT" >&2; exit 2 ;;
esac

R="$T/root"
# 依赖：链接期依赖由 dpkg-shlibdeps 算出，缺了说明构建脚本漏了这一步（手写表容易漏）
deps="$(dpkg-deb -f "$DEB" Depends)"
for d in libc6 libstdc++6 libfcitx5core7 'fcitx5 (>= 5.0.14)'; do
    [[ "$deps" == *"$d"* ]] || bad "Depends 缺 $d"
done

# 关键文件
for f in usr/lib/flypyqf/wind_input usr/lib/flypyqf/wind_input_sync usr/lib/flypyqf/wind_setting \
         usr/share/fcitx5/addon/flypyqf.conf usr/share/fcitx5/inputmethod/flypyqf.conf \
         usr/share/applications/flypyqf-setting.desktop usr/share/mime/packages/flypyqf.xml \
         usr/lib/flypyqf/data/compat.toml usr/share/X11/xkb/symbols/flypyqf; do
    [[ -e "$R/$f" ]] || bad "缺文件: $f"
done
addon="$(find "$R/usr/lib" -name libflypyqf.so -path '*fcitx5*' | head -1)"
[[ -n "$addon" ]] && ok "addon: ${addon#"$R"/}" || bad "缺 fcitx5 addon libflypyqf.so"
# Wayland 候选窗：CMake 缺 libwayland-dev / wayland-scanner 时只告警、照常出包（没有 Wayland 候选窗），
# 在发布门禁里把它升级成硬错——否则 Wayland 会话里候选窗静默不显示。
if [[ -n "$addon" ]]; then
    if readelf -d "$addon" 2>/dev/null | grep -q 'libwayland-client'; then ok "addon 带 Wayland 候选窗支持"
    else bad "addon 没链 libwayland-client（构建环境缺 libwayland-dev / libwayland-bin？）"; fi
fi

# 词库完整性（同 dev.sh verify_dist_data 的口径，只取最能说明「下载/生成失败」的几个）
D="$R/usr/lib/flypyqf/data"
check_min() {
    local p="$D/$1" min="$2"
    if [[ ! -f "$p" ]]; then bad "词库缺失: $1"; return; fi
    local sz; sz=$(stat -c%s "$p")
    if (( sz < min )); then bad "词库过小(${sz}B < ${min}B): $1"; else ok "词库 $1 (${sz}B)"; fi
}
# 小鹤音形QF 定制版：词库是入库的 flypy/kf/upz 方案（dev.sh assemble_data 从仓库 data/ 原样复制），
# 不依赖 .cache 的外部下载——校验这些确定随包分发的代表性文件。
check_min schemas/flypy/00_xh.wdat 1000000
check_min schemas/flypy/83_pz.dict.yaml 500000
check_min schemas/flypy/ix.xh.yaml 50000
check_min schemas/flypy/11_fl.dict.yaml 10000
check_min schemas/flypy/31_vt.dict.yaml 2000
check_min schemas/flypy/53_qmz.dict.yaml 5000
check_min opencc/STPhrases.octrie 100000
check_min opencc/STCharacters.octrie 10000
check_min opencc/HKVariants.octrie 500
check_min opencc/STVariants.octrie 2000
# 上游 pinyin_map.txt / stroke 词库由 .cache 生成、CI 无缓存时不产出，不作为硬门禁。
# 平台专属策略不得带 Windows 规则：Linux 版 compat.toml 必须是零规则（gen-compat.sh 的产物）
# （字段说明注释里会提到 Weixin.exe 之类的例子，只看非注释行：出现任何表头 / 键值就是带了规则）
noncomment="$(grep -vE '^[[:space:]]*(#|$)' "$D/compat.toml" || true)"
if [[ -n "$noncomment" ]]; then bad "compat.toml 含非注释内容（应为零规则）"; else ok "compat.toml 零规则"; fi

# 包里不得再带一次性配置脚本：装完 deb、在 Fcitx5 里添加输入法就必须能用
if [[ -e "$R/usr/bin/flypyqf-setup" ]]; then bad "包里不应再有 usr/bin/flypyqf-setup"; else ok "无 flypyqf-setup"; fi

# ELF：机器类型 + glibc 符号版本上限
n=0
while IFS= read -r f; do
    desc="$(readelf -h "$f" 2>/dev/null | awk -F: '/Machine:/ {sub(/^ +/,"",$2); print $2}' || true)"
    [[ -n "$desc" ]] || continue
    n=$((n + 1))
    rel="${f#"$R"/}"
    if [[ "$desc" != "$ELF_MACHINE" ]]; then bad "$rel 机器类型是「$desc」，期望「$ELF_MACHINE」"; continue; fi
    top="$(readelf -sW --dyn-syms "$f" 2>/dev/null | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -Vu | tail -1 || true)"
    if [[ -n "$top" ]] && [[ "$(printf '%s\n%s\n' "$top" "$MAX_GLIBC" | sort -V | tail -1)" != "$MAX_GLIBC" ]]; then
        bad "$rel 需要 GLIBC_$top（> $MAX_GLIBC）"
    else
        ok "$rel ($desc, glibc ≤ ${top:-无})"
    fi
done < <(find "$R" -type f \( -perm /111 -o -name '*.so*' \))
(( n >= 4 )) || bad "只找到 $n 个 ELF（期望 wind_input / wind_input_sync / wind_setting / libflypyqf.so）"

# 权限
# 先取结果再判断：`find | grep -q` 在 pipefail 下，grep 一匹配就退出、find 吃 SIGPIPE(141)，
# 整条管道判失败 → 走进 else 打 ✓，恰在可写文件很多（权限归一整体失效）时假通过。
writable="$(find "$R" ! -type l -perm /022)"
if [[ -n "$writable" ]]; then
    bad "存在 group/other 可写的文件："; sed "s|^$R|    |" <<<"$writable" >&2
else ok "无 group/other 可写文件"; fi

# maintainer 脚本
for s in postinst postrm; do
    [[ -f "$T/ctl/$s" ]] || continue
    if sh -n "$T/ctl/$s"; then ok "$s 语法 OK"; else bad "$s 语法错误"; fi
done

(( fail == 0 )) && echo "== 通过" || { echo "== 未通过" >&2; exit 1; }
