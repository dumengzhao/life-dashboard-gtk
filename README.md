# Life Dashboard · GTK3 原生面板

Linux 桌面常驻信息面板：时钟、农历节气节日、月历、天气、7 日预报、12 小时走势、室内温湿度、十二生肖。
用 **GTK3 + Cairo 原生绘制**，常驻内存约 **45 MB**、空闲 CPU 约 **5%**，无浏览器引擎、无前端构建。

## 截图

| 暗色 | 亮色 |
| --- | --- |
| ![dark](docs/screenshot-dark.jpg) | ![light](docs/screenshot-light.jpg) |

> 截图里的城市与天气是示例数据（`--fixture`），仓库不含真实位置与接口地址。

## 功能

| 区域 | 内容 |
| --- | --- |
| 左栏 40% | 实时时钟（服务器校时）、今日信息（公历/农历/干支/生肖）、含农历与节日的月历（今日红框、周末节假日蓝字、点击选中 30 s；在日历区用鼠标或触摸按住左右拖动可跟手翻月，松手拖过 1/4 宽才切换，未过阈值或拖回原点时缓动回弹；翻到其他月份后 60 秒无操作自动回到当前月） |
| 右栏 60% | 天气卡片（顶部日出/日落/气压/风力、当前城市、实时温度与体感、湿度、描述/图标、最低/最高与更新时间、室内温湿度 `23.6°/48%`（来自智能家居配置选中的温湿度计，无选中/离线显示 `--`））、12 小时温度走势（节点天气图标 + 顶部温度/底部小时天气；连续相同天气只显示首列，底部天气字号加大）、7 日预报（最高/最低温双折线分轨 + 节点日/夜天气图标）、十二生肖高亮 |
| 全局 | 16:9 内容区自适应（水平居中、垂直靠顶，屏幕更高时剩余空间留在下方）+ 圆角外边框；采用语义化配色 token 主题（背景渐变/环境光/透视网格/HUD 角标/时钟/日历/折线/卡片统一由当前主题驱动），内置 10 套配色：夜之城 2077、全息幻彩、血月赤刃、赛博山海、极光终端、熔岩机甲、雷霆冰蓝、落日蒸汽波、黑金奢华、酸性初号机；鼠标悬浮到时钟分钟上方、面板上边框处会浮现「主题 ▾」按钮（移开自动隐藏，展开下拉时保持显示），点击可打开下拉直接换主题；托盘「配色主题」「发光强度（护眼微光/标准炫酷/高能赛博）」「透视网格」以及「主题自动切换 / 自动切换间隔」也可实时调整，或用命令行参数临时指定 |
| 底部智能家居区 | 无工具条标题行，4:3 等高于 16:9 的屏幕底部剩余空间：空调卡片支持开关/目标温度/模式/风速（自动 + 1-7 档条）控制；加湿器支持开关/模式/目标湿度/自清洁控制，并显示滤芯、缺水、自清洁状态；插座卡片显示实时功率、今日/近一月用电、设备温度与一周用电柱状图，支持主开关控制与物理锁禁用；另有温湿度计（温度/湿度/电池电量）、场景、电视、音箱、摄像机。设备列表来自 HA 设备注册表、按设备主控实体建卡，状态通过 WebSocket state_changed 实时订阅（16:9 屏自动隐藏）；托盘「智能家居设置…」可拖动摆放、切换页面、勾选显示、选择右上角温湿度计并配置 HA 连接与实体 |
| 托盘 | 显示面板 / 全屏切换 / 启动时全屏 / 主题明暗（自动/亮色/暗色）/ 配色主题（10 套）/ 发光强度（3 档）/ 透视网格 / 主题自动切换与间隔 / 立即刷新 / 检查更新 / 智能家居设置 / 设置 / 退出 |
| 天气特效 | 当前天气为雨/雪时，全屏叠加雨丝或雪花（3xx=雨、4xx=雪、404 等=雨夹雪），随天气自动开关 |
| 自动更新 | 启动 30 秒后与每 30 分钟自动检查 GitHub Releases；发现新版自动下载、自检、原子替换并重启，无需操作（AppImage 替换自身；deb 更新写到 `~/.local/bin/life-panel`，启动器优先使用）；托盘仍可手动检查/更新 |
| 常驻 | systemd 用户服务，登录即启动；关窗收进托盘；崩溃 3 秒内自动拉起 |

## 技术栈

| 项 | 选型 |
| --- | --- |
| 窗口 / 排版 | gtk-rs 0.18（GTK3）、Cairo 自绘、Pango 排版 |
| 农历 / 节气 / 节日 | `tyme4rs 1.5.1`（6tail 的 Tyme 系列，含干支、生肖、法定假日） |
| HTTP | `ureq`（天气接口 + HTTP 兜底校时） |
| 托盘 | `ksni 0.3`（纯 Rust StatusNotifierItem） |
| 资源 | 背景图、图标字体、图标码表全部 `include_bytes!` 编进二进制，无外部文件依赖 |

## 快速开始

```bash
cargo build --release
./run.sh            # 1280x960（4:3）窗口
./run.sh --full     # 全屏
```

命令行参数：

| 参数 | 作用 |
| --- | --- |
| `--full` / `--windowed` | 强制全屏 / 强制窗口（覆盖启动配置） |
| `--no-tray` | 不启动托盘（省约 20 MB，此时关窗即退出） |
| `--dump` / `--dump-json` / `--dump-year YYYY` | 打印日历与天气数据，不建窗口 |
| `--shot out.png W H [--dark] [--nodata] [--fixture]` | 离屏渲染一帧（`--fixture` 注入示例天气，截图用） |
| `--settings` | 启动即打开数据源设置窗口 |
| `--ha-settings` | 启动即打开智能家居设置窗口（布局/温湿度计选择预览） |
| `--check-update` | 命令行检查并安装更新（脚本/测试用） |
| `--effect rain\|snow\|sleet` | 强制天气特效（测试/截图用，忽略当前天气） |
| `--theme <id>` | 指定本次启动的配色主题（之后有设置保存时随当前状态写入配置），可选 nightcity / holo / crimson / guochao / aurora / mecha / arc / sunset / obsidian / acid |
| `--glow <档位>` | 指定本次启动的发光强度（之后有设置保存时随当前状态写入配置）：soft（护眼微光）/ normal（标准炫酷，默认）/ high（高能赛博） |
| `--theme-interval <秒>` | 指定主题自动切换间隔秒数（默认 60 秒，范围 5~86400，不写配置直到下次保存） |
| `--version` | 打印版本号后退出 |

> 发布源默认是 GitHub Releases；设 `LIFE_UPDATE_BASE`（如 `https://你的镜像`）可指向自建镜像，
> 目录结构需保持 `/releases/latest`、`/releases/download/<tag>/LifeDashboard-x86_64.AppImage` 与 `/releases/download/<tag>/life-panel_<版本>_amd64.deb`。

## 常驻与开机自启

`life-panel.service` 是 systemd **用户**服务，`enable` 到 `graphical-session.target`，登录即启动：

```bash
cp life-panel.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now life-panel

> 若桌面会话未启动 graphical-session.target（例如 fnOS），systemd 自启不会触发；可 systemctl --user disable life-panel 后改用 XDG 自启动：~/.config/autostart/life-panel.desktop 中 Exec=/usr/bin/life-panel。

systemctl --user status life-panel      # 状态
systemctl --user restart life-panel     # 改完代码后重启
systemctl --user stop life-panel        # 停止
journalctl --user -u life-panel -f      # 看日志
```

- `Restart=always` + `RestartSec=3`：进程崩溃/被杀 3 秒内自动拉起（实测 `kill -9` 后 < 6 s 恢复）
- **关窗 = 收进托盘**（进程继续跑）；托盘「显示面板」或单击图标叫回
- **真正退出**：托盘「退出面板」，或 `systemctl --user stop life-panel`
- 是否全屏由 `~/.config/life-panel/startup_full` 决定（托盘「启动时全屏」可切换，立即生效且下次启动沿用）
- 全屏时鼠标静置 3 秒后自动隐藏指针，移动或点击即恢复；退出全屏自动恢复

## 配置文件与状态

| 路径 | 内容 |
| --- | --- |
| `~/.config/life-panel/theme` | 依次为 暗色(0/1)、手动(0/1)、主题ID、发光档位(soft/normal/high)、透视网格(0/1)、自动切换(0/1)、切换间隔秒数(默认 60)，如 0 0 nightcity normal 1 0 60；兼容旧格式 |
| `~/.config/life-panel/startup_full` | `1` / `0`，启动是否全屏（默认 `0`） |
| `~/.local/share/fonts/qweather-icons.ttf` | 首次运行写入，并自动 `fc-cache`（用 `fc-list :file=` 检查索引，缓存丢了会重建） |
| `~/.config/life-panel/network.conf` | 数据源配置（见下节），权限 600 |
| `~/.config/life-panel/background.jpg` | 可选：覆盖内置亮色背景图（默认已打包背景图） |
| `~/.config/life-panel/ha_layout.json` | 智能家居设备布局（页码/栅格位置/显示开关/右上角温湿度计/HA 实体绑定），由「智能家居设置」窗口保存 |
| `~/.config/life-panel/ha_api.conf` | Home Assistant 连接配置（地址与长期访问令牌），权限 600；留空即关闭 |

### 数据源配置

天气直连和风天气 API（JWT Ed25519 身份认证，v7 实时/7日/24小时接口）；地址与凭据**不在源码和二进制里**，只存在于本机配置；留空则关闭天气（界面显示 `--°`）。右上角室内温湿度由智能家居设置里选中的温湿度计提供，无选中/离线显示 `--`，不再回退 MQTT。

### Home Assistant 接入

在「智能家居设置」窗口填写 HA 地址与长期访问令牌，点击「测试连接并拉取实体」或左侧设备列表上方的「更新设备信息」；设置窗通过 WebSocket 查询 `config/device_registry/list` 与 `config/entity_registry/list` 获取整个设备列表并按设备聚合，每台设备只取一个主控实体（如空调优先于其温湿度附属传感器）生成一张卡片；左侧勾选加入/显示，点「移除」删除卡片。在 HA 中改了设备名称、增删设备或调整实体后，点「更新设备信息」会重新拉取整份设备注册表并同步所有卡片的名称、主控实体与补充实体（面板启动时也会自动同步一次）。面板状态通过 WebSocket 订阅 `state_changed` 事件实时更新（连接/重连时及每 30 秒用 `GET /api/states` 做一次全量兜底，未配置时不连接）；加湿器卡片已接入控制：开关调用 `humidifier.turn_on/turn_off`、模式调用 `humidifier.set_mode`、目标湿度调用 `humidifier.set_humidity`、自清洁调用 `button.press`；空调卡片接入 `climate.turn_on/turn_off`、`set_temperature`、`set_hvac_mode`、`set_fan_mode`（自动/1-7 档）；插座卡片主开关接入 `switch.turn_on/turn_off`，检测到物理控制锁时显示锁图标并禁用点击；其余设备卡片点击仍只读。地址或令牌留空即关闭 HA 接入并回到本地模拟状态（已保存布局保留）。

```ini
# ~/.config/life-panel/network.conf   chmod 600
qweather_host=<你的和风 API Host>
qweather_kid=<JWT 凭据 ID>
qweather_sub=<JWT 项目 ID>
qweather_key=<Ed25519 PKCS#8 私钥 Base64>
# city=城市编码；coord=经纬度（两种位置只生效一种）
qweather_loc_mode=city
qweather_city=101010100
qweather_lat=
qweather_lon=
```

配置方式二选一：

- 托盘菜单 →「设置…」→ 打开**独立的设置窗口**（无 parent、非模态，可单独移动/最小化，不受面板遮挡影响）
- 打开设置时若面板处于全屏，会先退出全屏（避免被全屏面板盖住），关闭设置后自动恢复全屏
- 位置方式二选一：城市编码或经纬度；未选中的输入框会置灰，不会同时使用
- 支持「显示密钥」，保存即生效（天气立即重拉）；Esc / 返回 / 关闭按钮都是收起窗口
- 命令行 `./life-panel --settings` 启动即打开该窗口；也可以手工编辑上面的文件（**手工编辑后需重启**，或在设置窗口里保存一次）

保存时会原子写入并设成 600 权限；修改后无需重启进程。

## 定时任务与校时

时钟显示 = **本地时钟 + 服务器偏移**，不直接信任本机时间。

| 任务 | 周期 | 实现 |
| --- | --- | --- |
| 校时 | 启动后 1 s 一次，之后每 **30 分钟** | glib 定时器 + 一次性短线程（UDP 一次往返） |
| 天气刷新 | 启动校时后（约 1–2 s），之后实时/小时每 5 分钟（小时每 30 分钟重拉、7 日每 1 小时重拉，跨午夜强制重拉） | glib 定时器 + 一次性短线程；和风 v7 实时/7日/24小时；GeoAPI 城市名按位置缓存 |
| 时钟重绘 | 对齐整秒，每秒 | 自排程 glib 定时器 |
| 动画 | 15 fps（面板可见时） | 主温度双色流光（局部重绘）；小时与 7 日折线为静态主题色；时钟为主题色 + 静态辉光（受发光强度控制）；雨雪特效整窗重绘；超宽农历文字跑马灯仅必要时 |

没有常驻 sleep 线程（实测进程 11 个线程，全部是 GTK / D-Bus 自身线程）。

### 时间源（国内优先）

| 顺序 | 源 | 协议 | 说明 |
| --- | --- | --- | --- |
| 1 | `ntp.aliyun.com` / `cn.pool.ntp.org` / `ntp.ntsc.ac.cn` | NTP（UDP 123，纯 std 实现） | 逐个探测取 RTT 最小；某源 RTT < 60 ms 提前结束 |
| 2 | `f.m.suning.com/api/ct.do` | HTTPS JSON | NTP 全失败时兜底 |
| 3 | `time.akamai.com` | HTTPS | 最后兜底 |
| — | 全部失败 | — | 退回本机时钟并打印告警 |

实测 `ntp.aliyun.com` RTT 33–46 ms，offset 约 20–35 ms，启动后约 1 秒完成。

## 打包

```bash
./packaging/build-appimage.sh   # → dist/LifeDashboard-x86_64.AppImage（约 2.4 MB）
./packaging/build-deb.sh        # → dist/life-panel_<版本>_amd64.deb（约 1.8 MB）
```

**deb 安装**（Debian/Ubuntu）：

```bash
sudo apt install ./life-panel_*.deb
systemctl --user enable --now life-panel   # 开机（登录）自启
```

依赖声明为 `libgtk-3-0 libpango-1.0-0 libcairo2 libgdk-pixbuf-2.0-0 libfontconfig1`，
推荐安装 `fonts-noto-cjk`。包内包含 `/usr/lib/life-panel/life-panel`（实际程序）、`/usr/bin/life-panel`（启动器，
优先运行 `~/.local/bin/life-panel` 自更新副本）、桌面项、图标、systemd 用户单元与 MIT 许可证；
版本、维护者等元信息见 `packaging/build-deb.sh`。

- 依赖系统 GTK3 / Pango / Cairo / gdk-pixbuf / fontconfig（GNOME、KDE、Xfce 桌面自带）；ISO 里不含这些库，所以只有 2.5 MB
- 图标字体与背景已编进二进制；首次运行自动安装字体
- Ubuntu 22.04+ 若提示无法挂载，安装 `libfuse2`，或用 `APPIMAGE_EXTRACT_AND_RUN=1` 运行
- GitHub Release 里也上传了同一个 AppImage

## 性能

| 项 | 值 |
| --- | --- |
| PSS / RSS | 45 MB / 88 MB（16:9 全屏，亮色背景图） |
| 空闲 CPU | 约 5% |
| 二进制约 | 4.9 MB |
| AppImage | 2.5 MB |

月历内容（月份大数字、表头、42 格日期与边框）在「月份变化 / 选中格变化 / 窗口尺寸变化」时才重绘，
结果缓存为一张 ARGB surface；滚动动画每帧只重画那几格溢出文字。HiDPI 下自动跳过缓存直接绘制。

> 面板静态内容缓存为单张场景图，雨雪动画帧只贴图并叠加粒子；1920×1200 实测写实下雪约 9–10% CPU（优化前圆点版约 14%）、PSS 约 73 MB，晴/阴无特效时约 5% / 45 MB。

> CPU 那 5% 基本都花在「8 格超宽节日名的 15 fps 横向跑马灯」上。若不需要滚动，把溢出文字改成省略号
> 可降到 1% 以下，代价是超长文字被截断而不是滚动。

## 已知限制

1. **滚动文字**：超宽节日名 18 px/s 横向滚动；静态截图里是滚动中的一帧（被裁切属正常）。
2. **持久化**：所有状态都在 `~/.config/life-panel/` 下的文件里。
3. **字体**：使用系统的 Noto Sans CJK SC，未安装汉字字体时会出现方框。
4. **窗口位置**：Wayland 下客户端不能指定窗口位置，启动全屏延后 300 ms 让窗口管理器先记住正常几何；退出全屏即普通窗口。
5. **依赖**：需要系统 GTK3 运行库；AppImage 挂载需要 libfuse2。
6. **节假日数据**：来自 `tyme4rs 1.5.1`（已含 2027 年安排），随依赖升级更新。

## 目录结构

```
├── src/
│   ├── main.rs       窗口、输入、定时器、消息循环、systemd/主题/全屏状态
│   ├── render.rs     Cairo 绘制（比例坐标、日历静态层缓存）
│   ├── calendar.rs   月历模型（tyme4rs + 补充节日表）
│   ├── weather.rs    天气接口、HTTP 校时、NTP 校时
│   ├── ha.rs         智能家居模拟状态、动作与布局配置
│   ├── ha_api.rs     Home Assistant 只读轮询客户端与实体状态映射
│   ├── ha_ui.rs      底部智能家居卡片绘制与命中测试
│   ├── ha_settings.rs 智能家居设置窗口（拖动布局/温湿度计/HA 配置与动态增删实体绑定）
│   └── tray.rs       StatusNotifierItem 托盘与菜单
├── assets/           背景图、应用图标、和风图标字体与码表
├── docs/             截图
├── packaging/        AppImage 打包脚本、.desktop 自启模板
├── life-panel.service
└── run.sh
```

## 素材与授权

- `assets/qweather-icons.ttf` 来自和风天气图标字体，对外分发前请自行确认其许可。
- `assets/bg-blur.jpg` 是打包进二进制的亮色背景图；`assets/icon.png` 为本项目绘制。
- 本项目以 [MIT](LICENSE) 许可发布；第三方依赖各自遵循其许可（gtk-rs、tyme4rs 等均为 MIT/Apache-2.0）。
