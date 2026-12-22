#!/bin/sh
# qr-magnifier.sh — 容器内运行：把微信登录窗的二维码区域放大后写入共享挂载目录。
# 背景：首次扫码没有自动化旁路（上游 USER_TEST.md 亦要求人工扫码），本脚本只做呈现放大。
# 输出：/config/files/qr-live/qr.png（宿主机 ~/.config/weixin-runtime/files/qr-live/）
# 宿主机用任意静态服务器（如 python3 -m http.server 3102）serve 该目录即可手机扫码。
# 用法：docker exec -d weixin-runtime sh /tmp/qr-magnifier.sh
# 停止：pkill -f qr-magnifier
# 注意：微信窗口无论被拖到哪里都会跟踪（动态读 xdotool 位置）。
set -u

DISPLAY=:20
export DISPLAY
OUT=/config/files/qr-live
mkdir -p "$OUT"

cat > "$OUT/index.html" <<'EOF'
<!DOCTYPE html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>微信扫码放大镜</title>
<style>body{margin:0;background:#111;display:flex;flex-direction:column;align-items:center;justify-content:center;min-height:100vh}
img{image-rendering:pixelated;width:min(92vw,680px)}
p{color:#888;font:14px sans-serif}</style>
<script>setInterval(()=>{document.getElementById('q').src='qr.png?'+Date.now()},1500)</script>
</head>
<body><img id="q" src="qr.png"><p>微信扫码登录 · 每 1.5s 自动刷新</p></body></html>
EOF

# 窗口几何（scale=2.0 渲染实测 2026-12-22）：登录窗 560x760，
# QR 区相对窗口左上偏移 (+130,+130)，尺寸 340x420
REL_X=130
REL_Y=130
CROP_W=340
CROP_H=420

while true; do
  WID=$(xdotool search --name "^微信$" 2>/dev/null | head -1)
  if [ -z "$WID" ]; then
    echo "wechat window gone — stopping magnifier" >&2
    exit 0
  fi
  POS=$(xdotool getwindowgeometry "$WID" 2>/dev/null | grep Position | grep -oE "[0-9]+,[0-9]+" | head -1)
  if [ -z "$POS" ]; then sleep 1.5; continue; fi
  WX=${POS%,*}
  WY=${POS#*,}
  CX=$((WX + REL_X))
  CY=$((WY + REL_Y))
  [ "$CX" -lt 0 ] && CX=0
  [ "$CY" -lt 0 ] && CY=0
  ffmpeg -y -loglevel error -f x11grab -video_size ${CROP_W}x${CROP_H} -i :20+${CX},${CY} \
    -vf "scale=iw*2:ih*2:flags=neighbor" -frames:v 1 -update 1 "$OUT/qr.png" 2>/dev/null
  sleep 1.5
done
