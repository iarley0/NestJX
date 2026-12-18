import {
  BadRequestException, Body, Controller, Delete, Get, Header, HttpCode, HttpException, HttpStatus,
  Injectable, Module, Param, ParseIntPipe, Post, Put, Query, ValidationPipe,
} from '@nestjs/common'
import { IsString, Length } from 'class-validator'

class ItemDto {
  @IsString()
  @Length(1, 80)
  name!: string
}

const validateItem = new ValidationPipe({ transform: true, whitelist: true, forbidNonWhitelisted: true })

type Item = { id: number; name: string }

@Injectable()
class ItemsService {
  private readonly items: Item[] = []
  private nextId = 1

  list(search?: string) {
    return this.items.filter((item) => !search || item.name.toLowerCase().includes(search.toLowerCase()))
  }
  create(name: string) {
    const item = { id: this.nextId++, name }
    this.items.push(item)
    return item
  }
  update(id: number, name: string) {
    const item = this.get(id)
    item.name = name
    return item
  }
  remove(id: number) {
    const item = this.get(id)
    this.items.splice(this.items.indexOf(item), 1)
  }
  get(id: number) {
    const item = this.items.find((entry) => entry.id === id)
    if (!item) throw new HttpException('Item not found', HttpStatus.NOT_FOUND)
    return item
  }
}

@Controller('items')
class ItemsController {
  constructor(private readonly items: ItemsService) {}

  @Get()
  list(@Query('search') search?: string | string[]) {
    if (Array.isArray(search)) throw new BadRequestException('Provide only one search term')
    return this.items.list(search)
  }

  @Get(':id')
  get(@Param('id', ParseIntPipe) id: number) { return this.items.get(id) }

  @Put(':id')
  update(@Param('id', ParseIntPipe) id: number, @Body(validateItem) body: ItemDto) {
    return this.items.update(id, body.name)
  }

  @Delete(':id')
  @HttpCode(HttpStatus.NO_CONTENT)
  remove(@Param('id', ParseIntPipe) id: number) {
    this.items.remove(id)
  }

  @Post()
  @HttpCode(HttpStatus.CREATED)
  @Header('X-Resource-Type', 'item')
  create(@Body(validateItem) body: ItemDto) {
    return this.items.create(body.name)
  }
}

@Module({ controllers: [ItemsController], providers: [ItemsService] })
export class AppModule {}
