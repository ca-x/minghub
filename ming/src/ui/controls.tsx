import { createMotion, effect, platform, reduceMotion, signal, Text, token, View } from "nsh";
import { Area, Line, Plot } from "nsh/base/plot";
import {
  Alert, AlertDescription, AlertDialog, AlertDialogAction, AlertDialogCancel,
  AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader,
  AlertDialogTitle, Badge, Button, Card, CardAction, CardContent, CardDescription,
  CardHeader, CardTitle, DescriptionDetails, DescriptionItem, DescriptionList,
  DescriptionTerm, Empty, EmptyHeader, EmptyTitle, Field, FieldContent,
  FieldDescription, FieldError, FieldLabel, Icon, Input, Select, Switch, Tooltip,
  type IconName, type InputProps, type SelectProps, type SwitchProps,
} from "nsh-longbridge";

export const touch = platform.os === "ios" || platform.os === "android";

type Labelled = { label: string; hint?: string };
export function TextField(props: InputProps & Labelled) {
  return (
    <Field invalid={props.invalid} disabled={props.disabled}>
      <FieldLabel><Text class="text-sm font-medium text-foreground">{props.label}</Text></FieldLabel>
      <Input accessibilityLabel={props.label} size={props.size ?? "md"}
        testID={props.testID} value={props.value} placeholder={props.placeholder}
        keyboardType={props.keyboardType} autoCapitalize="none" autoCorrect={false}
        onSubmit={props.onSubmit} onChange={props.onChange} />
      {props.hint && (props.invalid ? <FieldError>{props.hint}</FieldError> : <FieldDescription>{props.hint}</FieldDescription>)}
    </Field>
  );
}

export function SetupLinkField(props: InputProps & Labelled & { reveal: string; conceal: string }) {
  const revealed = signal(false);
  return (
    <Field invalid={props.invalid}>
      <FieldLabel><Text class="text-sm font-medium text-foreground">{props.label}</Text></FieldLabel>
      <View class="flex-row items-center gap-2">
        <Input class="flex-1 min-w-0" accessibilityLabel={props.label} value={props.value}
          keyboardType="url" autoCapitalize="none" autoCorrect={false} masked={!revealed()}
          size={props.size} onChange={props.onChange} />
        <Button variant="ghost" size={props.size} iconOnly icon={revealed() ? "eye-off" : "eye"}
          accessibilityLabel={revealed() ? props.conceal : props.reveal}
          onPress={() => revealed.set(!revealed())} />
      </View>
      {props.hint && (props.invalid ? <FieldError>{props.hint}</FieldError> : <FieldDescription>{props.hint}</FieldDescription>)}
    </Field>
  );
}

export function SelectField(props: SelectProps & Labelled) {
  return (
    <Field disabled={props.disabled}>
      <FieldLabel><Text class="text-sm font-medium text-foreground">{props.label}</Text></FieldLabel>
      <Select accessibilityLabel={props.label} items={props.items} value={props.value}
        size={props.size} placeholder={props.placeholder} onChange={props.onChange} />
    </Field>
  );
}

export function SettingRow(props: SwitchProps & Labelled) {
  return (
    <Field orientation="horizontal" disabled={props.disabled} class="items-center py-2 min-h-12">
      <FieldContent>
        <FieldLabel><Text class="text-sm font-medium text-foreground">{props.label}</Text></FieldLabel>
        {props.hint && <FieldDescription>{props.hint}</FieldDescription>}
      </FieldContent>
      <Switch accessibilityLabel={props.label} checked={props.checked} disabled={props.disabled}
        testID={props.testID} onChange={props.onChange} />
    </Field>
  );
}

export function SummaryCard(props: {
  title: string; body?: string; meta?: string; action?: string; onAction?: () => void;
  children?: ReturnType<typeof View> | ReturnType<typeof View>[]; class?: string;
}) {
  return (
    <Card class={props.class}>
      <CardHeader>
        <CardTitle class="font-bold">{props.title}</CardTitle>
        {props.body && <CardDescription>{props.body}</CardDescription>}
        {props.meta && <Badge variant="outline">{props.meta}</Badge>}
        {props.action && <CardAction>
          <Button variant="ghost" onPress={props.onAction}>{props.action}</Button>
        </CardAction>}
      </CardHeader>
      {props.children && <CardContent>{props.children}</CardContent>}
    </Card>
  );
}

export function Section(props: { title: string; children: ReturnType<typeof View> | ReturnType<typeof View>[] }) {
  return (
    <Card>
      <CardHeader>
        <CardTitle class="font-semibold">{props.title}</CardTitle>
      </CardHeader>
      <CardContent class="gap-3">{props.children}</CardContent>
    </Card>
  );
}

export function Notice(props: {
  message: string; warning?: boolean; action?: string; onAction?: () => void;
  dismiss?: string; onDismiss?: () => void;
}) {
  return (
    <Alert variant={props.warning ? "warning" : "info"}>
      <AlertDescription>{props.message}</AlertDescription>
      {(props.action || props.dismiss) && <View class="flex-row flex-wrap gap-2">
        {props.action && <Button variant="outline" onPress={props.onAction}>{props.action}</Button>}
        {props.dismiss && <Button variant="ghost" onPress={props.onDismiss}>{props.dismiss}</Button>}
      </View>}
    </Alert>
  );
}

export function ConfirmAction(props: {
  open: boolean; title: string; body: string; confirm: string; cancel: string;
  danger?: boolean; onConfirm: () => void; onCancel: () => void;
}) {
  return (
    <AlertDialog open={props.open} onOpenChange={({ open, reason }) => {
      if (!open && reason !== "select") props.onCancel();
    }}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{props.title}</AlertDialogTitle>
          <AlertDialogDescription>{props.body}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>{props.cancel}</AlertDialogCancel>
          <AlertDialogAction variant={props.danger ? "destructive" : "default"} onPress={props.onConfirm}>
            {props.confirm}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

export function Details(props: { title?: string; columns?: number; terms: string[]; details: string[] }) {
  return (
    <View class="gap-2">
      {props.title && <Text class="font-bold text-foreground">{props.title}</Text>}
      <DescriptionList orientation={props.columns ? "vertical" : "horizontal"} columns={props.columns ?? 1}>
        {props.terms.map((term, index) => (
          <DescriptionItem>
            <DescriptionTerm>{term}</DescriptionTerm>
            <DescriptionDetails>{props.details[index]}</DescriptionDetails>
          </DescriptionItem>
        ))}
      </DescriptionList>
    </View>
  );
}

export function EmptyResults(props: { title: string }) {
  return <Empty class="py-4"><EmptyHeader><EmptyTitle>{props.title}</EmptyTitle></EmptyHeader></Empty>;
}

export function CopyAddress(props: { label: string; value: string; copyLabel: string; copy: (value: string) => void }) {
  return <View class="gap-1">
    <Text class="text-sm text-muted-foreground">{props.label}</Text>
    <View class="flex-row items-center rounded-md border border-border bg-muted pl-3 gap-2">
      <Text class="flex-1 min-w-0 text-sm text-foreground tabular-nums">{props.value}</Text>
      <IconAction icon="copy" label={props.copyLabel} onPress={() => props.copy(props.value)} />
    </View>
  </View>;
}

export function PulseIcon(props: { icon: IconName; tone?: "success" | "warning" | "muted"; sample?: string | number | null }) {
  const motion = createMotion();
  let previous = props.sample;
  effect(() => {
    const sample = props.sample;
    if (sample != null && sample !== previous && !reduceMotion()) {
      void motion.play({
        duration: token("duration"), easing: "easeOut",
        keyframes: [{ opacity: 0.55 }, { opacity: 1 }],
      });
    }
    previous = sample;
  });
  return <View style={motion.style}>
    <Icon name={props.icon} size="sm" class={props.tone === "success" ? "text-success" :
      props.tone === "warning" ? "text-warning" : "text-muted-foreground"} />
  </View>;
}

export type DeviceHealth = { label: string; tone: "success" | "warning" | "muted"; heartbeat?: number };
export function DeviceStatus(props: { health: DeviceHealth }) {
  return <View class="flex-row items-center gap-2">
    <PulseIcon icon={props.health.tone === "warning" ? "triangle-alert" : props.health.tone === "muted" ? "minus" : "activity"}
      tone={props.health.tone} sample={props.health.tone === "success" ? props.health.heartbeat : undefined} />
    <Text class={props.health.tone === "success" ? "text-sm text-success" :
      props.health.tone === "warning" ? "text-sm text-warning" : "text-sm text-muted-foreground"}>{props.health.label}</Text>
  </View>;
}

export function NetworkRows(props: {
  label: string; rows: { id: string; title: string; description: string; health?: DeviceHealth }[];
  empty: string; onSelect: (id: string) => void;
}) {
  return (
    <View class="gap-1" accessibilityLabel={props.label}>
      {props.rows.length === 0 && <EmptyResults title={props.empty} />}
      <Each of={props.rows} key={(row) => row.id}>
        {(row) => (
          <Button variant="ghost" iconEnd="chevron-right" iconClass="text-muted-foreground"
            class="w-full justify-between rounded-md px-3 py-3 transition-colors duration-150 hover:bg-muted active:bg-accent"
            style={{ minHeight: 56, height: "auto" }} accessibilityLabel={row().title}
            accessibilityDescription={[row().description, row().health?.label].filter(Boolean).join(" · ")}
            onPress={() => props.onSelect(row().id)}>
            <View class="flex-1 min-w-0 gap-1">
              <Text class="text-sm font-medium text-foreground truncate">{row().title}</Text>
              {!!row().description && <Text class="text-sm text-muted-foreground">{row().description}</Text>}
              {row().health && <DeviceStatus health={row().health!} />}
            </View>
          </Button>
        )}
      </Each>
    </View>
  );
}

export function IconAction(props: {
  icon: IconName; label: string; onPress: () => void; disabled?: boolean; testID?: string;
}) {
  return (
    <Button variant="ghost" size={touch ? "lg" : "md"} icon={props.icon} iconOnly
      accessibilityLabel={props.label} onPress={props.onPress} disabled={props.disabled} testID={props.testID}
      tooltip={!touch ? <Tooltip>{props.label}</Tooltip> : undefined} />
  );
}

export function TrafficRate(props: { label: string; values: number[]; upload?: boolean }) {
  const latest = () => (props.values.at(-1) ?? 0).toFixed(1) + " KiB/s";
  return (
    <View class="flex-1 gap-1 rounded-lg bg-muted px-3 py-2">
      <View class="flex-row items-center gap-2">
        <PulseIcon icon={props.upload ? "chevron-up" : "chevron-down"} sample={latest()} />
        <Text class="text-sm text-muted-foreground">{props.label}</Text>
      </View>
      <Text class="text-lg font-bold text-foreground tabular-nums">{latest()}</Text>
      <Plot data={props.values.map((rate, index) => ({ index, rate }))} x="index" y="rate"
        yScale={{ type: "linear", domain: [0, Math.max(1, ...props.values)] }}
        accessibilityLabel={props.label + " " + latest()} class="h-8">
        <Area class={props.upload ? "fill-chart-2/20" : "fill-chart-1/20"} />
        <Line class={props.upload ? "stroke-chart-2 stroke-2" : "stroke-chart-1 stroke-2"} />
      </Plot>
    </View>
  );
}
