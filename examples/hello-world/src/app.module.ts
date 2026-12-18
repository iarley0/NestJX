import {
  BadRequestException,
  Body,
  Controller,
  Get,
  Header,
  HttpCode,
  Injectable,
  Module,
  Param,
  Post,
  Query,
} from '@nestjs/common'

@Injectable()
class GreetingService {
  greet(name: string, language?: string) {
    return { message: `${language === 'pt' ? 'Olá' : 'Hello'}, ${name}!` }
  }
}

@Controller()
class AppController {
  constructor(private readonly greetings: GreetingService) {}

  @Get()
  home() {
    return this.greetings.greet('world')
  }

  @Get('hello/:name')
  hello(@Param('name') name: string, @Query('lang') language?: string) {
    return this.greetings.greet(name, language)
  }

  @Post('hello')
  @HttpCode(202)
  @Header('X-Greeting', 'accepted')
  create(@Body('name') name: unknown) {
    if (typeof name !== 'string' || !name.trim()) {
      throw new BadRequestException('A name is required')
    }
    return this.greetings.greet(name)
  }
}

@Module({ controllers: [AppController], providers: [GreetingService] })
export class AppModule {}
