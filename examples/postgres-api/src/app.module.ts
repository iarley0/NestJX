import { Body, Controller, Get, Injectable, Module, type OnModuleDestroy, Param, ParseIntPipe, Post } from '@nestjs/common'
import { Pool } from 'pg'

@Injectable()
export class ItemsService implements OnModuleDestroy {
  readonly pool = new Pool({ connectionString: process.env.POSTGRES_URL ?? process.env.DATABASE_URL ?? 'postgres://nestjx:nestjx@127.0.0.1:5432/nestjx' })
  async onModuleDestroy() { await this.pool.end() }
  async list() { return (await this.pool.query('SELECT id, name FROM items ORDER BY id')).rows }
  async get(id: number) { return (await this.pool.query('SELECT id, name FROM items WHERE id = $1', [id])).rows[0] ?? null }
  async create(name: string) {
    return (await this.pool.query('INSERT INTO items(name) VALUES($1) RETURNING id, name', [name])).rows[0]
  }
  async remove(id: string) { await this.pool.query('DELETE FROM items WHERE id = $1', [id]) }
}

@Controller('items')
class ItemsController {
  constructor(private readonly items: ItemsService) {}
  @Get() list() { return this.items.list() }
  @Get(':id') get(@Param('id', ParseIntPipe) id: number) { return this.items.get(id) }
  @Post() create(@Body('name') name: string) { return this.items.create(name) }
}

@Controller()
class HealthController { @Get('health') health() { return { status: 'ok' } } }

@Module({ controllers: [ItemsController, HealthController], providers: [ItemsService] })
export class AppModule {}
