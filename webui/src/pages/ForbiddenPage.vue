<script setup lang="ts">
import { ShieldAlert } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { t } from '@/locales'
import AuthShell from '@/components/layout/AuthShell.vue'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from '@/components/ui/empty'
</script>

<template>
  <!-- COBALT_V1 D17(令⑰):错误页在公共壳内;RADIUM_V1 D10(令⑦):内容居卡片容器 -->
  <AuthShell>
    <div class="flex min-h-[60svh] items-center justify-center p-6">
      <Card class="w-full max-w-sm">
        <CardContent class="py-10">
          <h1 class="sr-only">{{ t('errors.forbiddenTitle') }}</h1>
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <MorphIcon :icon="ShieldAlert" reducedMotion="user" />
              </EmptyMedia>
              <EmptyTitle>{{ t('errors.forbiddenTitle') }}</EmptyTitle>
              <EmptyDescription>{{ t('errors.forbiddenBody') }}</EmptyDescription>
            </EmptyHeader>
            <EmptyContent>
              <Button as-child>
                <RouterLink to="/dashboard">
                  {{ t('errors.backHome') }}
                </RouterLink>
              </Button>
            </EmptyContent>
          </Empty>
        </CardContent>
      </Card>
    </div>
  </AuthShell>
</template>
