# 外部控制协议

监听本机 `127.0.0.1`。控制台的「外部控制」显示接收状态、端口占用错误与平滑强度。没有内置摄像头采集或 Python 子进程。

| 入口 | 数据 |
|---|---|
| UDP 11574 | 每个数据报一个 UTF-8 JSON 对象 |
| TCP 11574 | 每行一个 UTF-8 JSON 对象，以 LF 换行。支持拆包、连续多行和最多 4 个同时连接 |
| UDP 39539 | OSC 消息或 bundle，支持 VMC 部分头部和表情通道 |

JSON 每帧最多 16384 字节。无需握手。姿态为整帧更新，未发送的数值回到零。持续驱动建议每秒 30–60 帧。连续 2 秒无姿态数据后恢复自动动作。独立发送 control 不会打断当前姿态。

```json
{
  "yaw":0.14, "pitch":0.04, "roll":0,
  "gaze_x":0.3, "gaze_y":0.1,
  "eye_blink_l":0, "eye_blink_r":0,
  "jaw_open":0.5, "smile":0.8,
  "brow_up":0.3, "brow_angry":0, "snarl":0,
  "morphs":{"MouthSmile":0.7},
  "bones":{"LeftArm":[0,0,0.13,0.9915]}
}
```

头部旋转为弧度，视线范围 −1 到 1，表情权重范围 0 到 1。morphs 使用模型实际形变名，bones 使用关节名和相对静止姿态的局部四元数 [x,y,z,w]。同名形变优先使用 morphs，物理链和旋转约束可能再次修正骨骼。校准按钮用收到的当前朝向作为零点。切换模型时清除校准。

control 按清单 ID 设置开关、表情与镜头，状态会保留。空字符串清除表情，镜头传空字符串复位、传 @fit 自动适配。未知表情、镜头和开关 ID 忽略。以下示例假定模型清单定义了对应的表情、镜头与部件。

```json
{"control":{"expression":"smile","camera":"bust","toggles":{"sword":false}}}
```

## PowerShell 发送示例

```powershell
$udp = [Net.Sockets.UdpClient]::new()
$data = [Text.Encoding]::UTF8.GetBytes('{"jaw_open":0.75,"yaw":0.2}')
$udp.Send($data, $data.Length, '127.0.0.1', 11574)
$udp.Dispose()

$tcp = [Net.Sockets.TcpClient]::new('127.0.0.1',11574)
$line = '{"control":{"camera":"full","expression":"","toggles":{"sword":true}}}' + [char]10
$data = [Text.Encoding]::UTF8.GetBytes($line)
$tcp.GetStream().Write($data,0,$data.Length)
$tcp.Dispose()
```

VMC 子集支持 `/VMC/Ext/Bone/Pos` 的 Head 旋转，以及 `/VMC/Ext/Blend/Val` 的 Blink、Blink_L、Blink_R、EyeBlinkLeft、EyeBlinkRight、A、aa、JawOpen、Joy、Fun、Happy、Angry、Sorrow。需要驱动其他关节时使用 JSON 的 bones 字段。跨设备数据需要先由本机接收程序转发。
